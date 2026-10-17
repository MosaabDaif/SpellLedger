//! A small vim-style modal editor: the answer and retype boxes, and the writing editor.
//!
//! Answer boxes are single-line (Enter belongs to the app, not the editor). The
//! writing editor (`:draft`, `:e`, `spell check`) is the same editor with many lines.
//!
//! Yank and put use one internal register. Nothing here ever touches the system
//! clipboard: checked emails pass through this editor.
//!
//! - `buffer`: the text, as lines of characters.
//! - `motion`: where `w`, `e`, `f`, `iw` … go.
//! - `normal`: the NORMAL-mode command grammar and its table (what `:help` lists).

pub mod buffer;
pub mod motion;
mod normal;

use crossterm::event::KeyCode;

pub use buffer::{Buffer, Pos};
pub use normal::{INSERT_KEYS, NORMAL_KEYS, VISUAL_KEYS, WRITING_INSERT_KEYS, WRITING_KEYS};

use crate::key::Key;
use motion::Find;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    Normal,
    Insert,
    Replace,
    /// `v`: a run of characters is selected.
    Visual,
    /// `V`: whole lines are selected.
    VisualLine,
}

impl EditMode {
    /// INSERT or REPLACE: keys type text. NORMAL and VISUAL take commands.
    pub fn is_typing(self) -> bool {
        matches!(self, EditMode::Insert | EditMode::Replace)
    }
}

/// Where the cursor was and whether I was typing: what resuming puts back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub line: usize,
    pub col: usize,
    pub typing: bool,
}

/// What `y`, `d`, `c` and `x` keep for `p`: the editor's own register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Register {
    /// Part of a line, or a run across lines: put after the cursor.
    Chars(String),
    /// Whole lines: put below the cursor's line.
    Lines(String),
}

/// What the editor did with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The key was used.
    Done,
    /// Part of a longer command (`d`, `2`, `f`): waiting for more.
    Pending,
    /// Not an editor key. The command so far is dropped, as vim does.
    Unhandled,
}

/// A change as `.` replays it: the keys without their count, and the count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Change {
    count: Option<usize>,
    keys: Vec<Key>,
}

/// The whole state before a change, for undo.
#[derive(Clone, Debug)]
struct Snapshot {
    buf: Buffer,
    cursor: Pos,
}

pub struct Editor {
    buf: Buffer,
    cursor: Pos,
    mode: EditMode,
    /// Which characters can be typed in. Answer boxes take letters, spaces,
    /// apostrophes and hyphens; anything else is dropped.
    accept: fn(char) -> bool,
    /// The NORMAL-mode command being typed (`2d`, `f`, `ci` …).
    pending: normal::Pending,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The last `f`/`t`/`F`/`T`, for `;` and `,`.
    last_find: Option<(Find, char)>,
    /// The last change, which `.` replays.
    last_change: Change,
    /// While a change that entered INSERT is being typed: the change so far.
    recording: Option<Change>,
    /// Where the typed text starts in `recording`'s keys (after `i`, `cw` …).
    typed_from: usize,
    /// How many times the text typed in INSERT goes in: `3ix<Esc>` types `xxx`.
    insert_count: usize,
    /// In REPLACE: for each character typed, the one it replaced (`None` if it was
    /// appended), so Backspace can put them back.
    replaced: Vec<Option<char>>,
    /// The writing editor: Enter makes a new line, and `j`, `k`, `o` … work.
    multi: bool,
    register: Option<Register>,
    /// The column `j` and `k` aim for, kept across short lines (vim's curswant).
    want_col: Option<usize>,
    /// In VISUAL: where the selection started.
    anchor: Pos,
    /// Lines on screen, for Ctrl-d and Ctrl-u (half of it).
    page: usize,
    /// `3o`: each repeat of the typed text goes on a line of its own.
    repeat_on_new_line: bool,
    /// A vertical motion (`j`, `k` …) just ran: keep `want_col` for the next one.
    keep_want: bool,
}

impl Editor {
    /// A single-line editor that opens in INSERT, as answer boxes do.
    pub fn single_line(accept: fn(char) -> bool) -> Editor {
        let mut editor = Editor {
            buf: Buffer::default(),
            cursor: Pos::default(),
            mode: EditMode::Insert,
            accept,
            pending: normal::Pending::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_find: None,
            last_change: Change::default(),
            recording: None,
            typed_from: 0,
            insert_count: 1,
            replaced: Vec::new(),
            multi: false,
            register: None,
            want_col: None,
            anchor: Pos::default(),
            page: 20,
            repeat_on_new_line: false,
            keep_want: false,
        };
        // The box opens in INSERT: that first typing is a change like any other, so
        // `u` can undo it and `.` repeat it (as if it had started with `i`).
        editor.begin_change();
        editor.recording = Some(Change {
            count: None,
            keys: vec![Key::plain('i')],
        });
        editor.typed_from = 1;
        editor
    }

    /// The writing editor, holding `text`, in NORMAL with the cursor at the start.
    pub fn multi_line(text: &str) -> Editor {
        let mut editor = Editor::single_line(|c| !c.is_control());
        editor.buf = Buffer::from_text(text);
        editor.multi = true;
        editor.mode = EditMode::Normal;
        editor.recording = None;
        editor.undo.clear();
        editor
    }

    pub fn text(&self) -> String {
        self.buf.text()
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buf
    }

    /// What VISUAL selects: the first and last positions (both included), and whether
    /// it's whole lines.
    pub fn selection(&self) -> Option<(Pos, Pos, bool)> {
        let lines = match self.mode {
            EditMode::Visual => false,
            EditMode::VisualLine => true,
            _ => return None,
        };
        let (a, b) = (self.anchor.min(self.cursor), self.anchor.max(self.cursor));
        Some((a, b, lines))
    }

    /// How many lines the editor shows, for Ctrl-d and Ctrl-u.
    pub fn set_page(&mut self, lines: usize) {
        self.page = lines.max(2);
    }

    /// Moves the cursor (`]s` going to a flag). Only in NORMAL.
    pub fn set_cursor(&mut self, pos: Pos) {
        if self.mode == EditMode::Normal {
            self.cursor = pos;
            self.want_col = None;
            self.clamp_normal();
        }
    }

    /// Replaces `start..end` on one line with `text`, as one change `u` can undo
    /// (`z=` and `zw` correcting a word). The cursor goes to its start.
    pub fn replace(&mut self, start: Pos, end: Pos, text: &str) {
        self.begin_change();
        self.buf.delete(start, end);
        self.buf.insert_text(start, text);
        self.cursor = start;
        self.clamp_normal();
        self.end_change();
    }

    /// A paste from the terminal in INSERT: typed in at the cursor as it is (the
    /// terminal's paste, never read from the clipboard by us).
    pub fn paste(&mut self, text: &str) {
        if !self.multi || self.mode != EditMode::Insert {
            return;
        }
        let text: String = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|&c| c == '\n' || !c.is_control())
            .collect();
        self.cursor = self.buf.insert_text(self.cursor, &text);
        // Part of the change being typed, so `.` and a count repeat it too.
        if let Some(change) = &mut self.recording {
            change.keys.extend(text.chars().map(|c| match c {
                '\n' => Key::code(KeyCode::Enter),
                c => Key::plain(c),
            }));
        }
    }

    pub fn mode(&self) -> EditMode {
        self.mode
    }

    pub fn spot(&self) -> Spot {
        Spot {
            line: self.cursor.line,
            col: self.cursor.col,
            typing: self.mode.is_typing(),
        }
    }

    /// Back to a spot (resuming): the cursor there, kept inside the text, and in INSERT
    /// if I was typing. Typing at the end of a line goes on after its last character.
    pub fn return_to(&mut self, spot: Spot) {
        self.escape();
        let line = spot.line.min(self.buf.line_count() - 1);
        let len = self.buf.line_len(line);
        if spot.typing && len > 0 && spot.col >= len {
            self.set_cursor(Pos::new(line, len - 1));
            self.handle(Key::plain('a'));
        } else {
            self.set_cursor(Pos::new(line, spot.col));
            if spot.typing {
                self.handle(Key::plain('i'));
            }
        }
    }

    pub fn cursor(&self) -> Pos {
        self.cursor
    }

    /// The command typed so far, for the statusline's pending-keys area.
    pub fn pending_keys(&self) -> &[Key] {
        &self.pending.keys
    }

    /// True while `r` waits for its character (the cursor shows as REPLACE does).
    pub fn awaiting_replacement(&self) -> bool {
        self.pending.awaits_replacement()
    }

    /// Forgets a half-typed NORMAL command (the app used the key for something else).
    pub fn cancel_pending(&mut self) {
        self.pending = normal::Pending::default();
    }

    /// Feeds one key to the editor.
    pub fn handle(&mut self, key: Key) -> Outcome {
        match self.mode {
            EditMode::Normal | EditMode::Visual | EditMode::VisualLine => self.normal(key),
            EditMode::Insert | EditMode::Replace => self.typing(key),
        }
    }

    /// Leaves INSERT or REPLACE as Esc does. Used when the app takes Esc first
    /// (a mapping such as `jk`, or Esc pressed on the command line).
    pub fn escape(&mut self) {
        match self.mode {
            EditMode::Normal => self.cancel_pending(),
            EditMode::Visual | EditMode::VisualLine => {
                self.cancel_pending();
                self.mode = EditMode::Normal;
            }
            EditMode::Insert | EditMode::Replace => {
                self.typing(Key::ESC);
            }
        }
    }

    // INSERT and REPLACE.

    fn typing(&mut self, key: Key) -> Outcome {
        if let Some(change) = &mut self.recording {
            change.keys.push(key);
        }
        let line_len = self.buf.line_len(self.cursor.line);
        match (key.code, key.ctrl) {
            (KeyCode::Esc, _) => self.finish_insert(),
            (KeyCode::Enter, false) if self.multi => {
                self.cursor = self.buf.insert_text(self.cursor, "\n");
                self.replaced.clear();
            }
            (KeyCode::Backspace, false) | (KeyCode::Char('h'), true) => self.backspace(),
            (KeyCode::Char('w'), true) => {
                let start = word_start_before(self.buf.line(self.cursor.line), self.cursor.col);
                self.buf
                    .delete(Pos::new(self.cursor.line, start), self.cursor);
                self.cursor.col = start;
                self.replaced.clear();
            }
            (KeyCode::Char('u'), true) => {
                self.buf.delete(Pos::new(self.cursor.line, 0), self.cursor);
                self.cursor.col = 0;
                self.replaced.clear();
            }
            (KeyCode::Delete, false) => {
                if self.cursor.col < line_len {
                    let next = Pos::new(self.cursor.line, self.cursor.col + 1);
                    self.buf.delete(self.cursor, next);
                }
            }
            // Moving forgets what REPLACE's Backspace would put back: it belongs to
            // the letters typed where the cursor was.
            (KeyCode::Left, false) => {
                self.cursor.col = self.cursor.col.saturating_sub(1);
                self.replaced.clear();
            }
            (KeyCode::Right, false) => {
                self.cursor.col = (self.cursor.col + 1).min(line_len);
                self.replaced.clear();
            }
            (KeyCode::Up, false) if self.multi && self.cursor.line > 0 => {
                self.cursor.line -= 1;
                self.cursor = self.buf.clamp(self.cursor);
                self.replaced.clear();
            }
            (KeyCode::Down, false) if self.multi => {
                self.cursor.line += 1;
                self.cursor = self.buf.clamp(self.cursor);
                self.replaced.clear();
            }
            (KeyCode::Home, false) => {
                self.cursor.col = 0;
                self.replaced.clear();
            }
            (KeyCode::End, false) => {
                self.cursor.col = line_len;
                self.replaced.clear();
            }
            (KeyCode::Char(c), false) => {
                if (self.accept)(c) {
                    self.type_char(c);
                }
            }
            _ => return Outcome::Unhandled,
        }
        Outcome::Done
    }

    fn type_char(&mut self, c: char) {
        if self.mode == EditMode::Replace && self.cursor.col < self.buf.line_len(self.cursor.line) {
            self.replaced.push(self.buf.char_at(self.cursor));
            self.buf.set_char(self.cursor, c);
        } else {
            if self.mode == EditMode::Replace {
                self.replaced.push(None);
            }
            self.buf.insert(self.cursor, c);
        }
        self.cursor.col += 1;
    }

    fn backspace(&mut self) {
        if self.cursor.col == 0 {
            // At a line's start, join it to the line above (not in REPLACE).
            if self.multi && self.cursor.line > 0 && self.mode == EditMode::Insert {
                let line = self.cursor.line - 1;
                let end = Pos::new(line, self.buf.line_len(line));
                self.buf.delete(end, self.cursor);
                self.cursor = end;
            }
            return;
        }
        if self.mode == EditMode::Replace {
            // Backspace in REPLACE undoes the typing: it puts back what was there.
            let Some(original) = self.replaced.pop() else {
                self.cursor.col -= 1;
                return;
            };
            self.cursor.col -= 1;
            match original {
                Some(c) => self.buf.set_char(self.cursor, c),
                None => {
                    let next = Pos::new(self.cursor.line, self.cursor.col + 1);
                    self.buf.delete(self.cursor, next);
                }
            }
        } else {
            let before = Pos::new(self.cursor.line, self.cursor.col - 1);
            self.buf.delete(before, self.cursor);
            self.cursor = before;
        }
    }

    fn finish_insert(&mut self) {
        self.repeat_insert();
        self.want_col = None;
        self.mode = EditMode::Normal;
        self.replaced.clear();
        // Like vim, leaving INSERT puts the cursor on the last character typed.
        self.cursor.col = self.cursor.col.saturating_sub(1);
        self.clamp_normal();
        self.end_change();
        if let Some(change) = self.recording.take() {
            self.last_change = change;
        }
    }

    /// `3ix<Esc>`: the text typed goes in `insert_count` times in all.
    fn repeat_insert(&mut self) {
        let count = std::mem::replace(&mut self.insert_count, 1);
        let new_lines = std::mem::take(&mut self.repeat_on_new_line);
        let Some(change) = &self.recording else {
            return;
        };
        // The keys typed, without the Esc that ended them.
        let end = change.keys.len().saturating_sub(1);
        let typed: Vec<Key> = change.keys[self.typed_from.min(end)..end].to_vec();
        let recording = self.recording.take();
        for _ in 1..count {
            if new_lines {
                self.typing(Key::code(KeyCode::Enter));
            }
            for &key in &typed {
                self.typing(key);
            }
        }
        self.recording = recording;
    }

    /// Enters INSERT (or REPLACE) as part of the change typed so far.
    fn start_typing(&mut self, mode: EditMode) {
        self.mode = mode;
        self.replaced.clear();
        let change = self.pending.change();
        self.typed_from = change.keys.len();
        self.recording = Some(change);
    }

    // Undo.

    /// Call before changing the buffer.
    fn begin_change(&mut self) {
        self.undo.push(Snapshot {
            buf: self.buf.clone(),
            cursor: self.cursor,
        });
        self.redo.clear();
    }

    /// Call when a change is finished: one that changed nothing leaves no undo step.
    fn end_change(&mut self) {
        if self.undo.last().is_some_and(|s| s.buf == self.buf) {
            self.undo.pop();
        }
    }

    fn undo(&mut self, count: usize) {
        for _ in 0..count {
            let Some(snapshot) = self.undo.pop() else {
                break;
            };
            self.redo.push(Snapshot {
                buf: std::mem::replace(&mut self.buf, snapshot.buf),
                cursor: self.cursor,
            });
            self.cursor = snapshot.cursor;
        }
        self.clamp_normal();
    }

    fn redo(&mut self, count: usize) {
        for _ in 0..count {
            let Some(snapshot) = self.redo.pop() else {
                break;
            };
            self.undo.push(Snapshot {
                buf: std::mem::replace(&mut self.buf, snapshot.buf),
                cursor: self.cursor,
            });
            self.cursor = snapshot.cursor;
        }
        self.clamp_normal();
    }

    /// In NORMAL the cursor sits on a character, never past the last one.
    fn clamp_normal(&mut self) {
        self.cursor = self.buf.clamp(self.cursor);
        let len = self.buf.line_len(self.cursor.line);
        self.cursor.col = self.cursor.col.min(len.saturating_sub(1));
    }
}

/// Where INSERT's Ctrl-w deletes back to: blanks before the cursor, then one word
/// (or one run of punctuation).
fn word_start_before(line: &[char], col: usize) -> usize {
    let mut start = col;
    while start > 0 && line[start - 1].is_whitespace() {
        start -= 1;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if start > 0 {
        let word = is_word(line[start - 1]);
        while start > 0 && !line[start - 1].is_whitespace() && is_word(line[start - 1]) == word {
            start -= 1;
        }
    }
    start
}

#[cfg(test)]
mod tests;
