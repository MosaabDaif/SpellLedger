//! A small vim-style modal editor: the answer and retype boxes.
//!
//! The buffer is lines, so the same code can grow into the multi-line writing editor;
//! answer boxes are single-line (Enter belongs to the app, not the editor).
//!
//! Deliberately missing: registers, yank and put. Nothing here ever touches the
//! system clipboard (checked emails will pass through this editor one day).
//!
//! - `buffer`: the text, as lines of characters.
//! - `motion`: where `w`, `e`, `f`, `iw` … go.
//! - `normal`: the NORMAL-mode command grammar and its table (what `:help` lists).

pub mod buffer;
pub mod motion;
mod normal;

use crossterm::event::KeyCode;

pub use buffer::{Buffer, Pos};
pub use normal::{INSERT_KEYS, NORMAL_KEYS};

use crate::key::Key;
use motion::Find;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    Normal,
    Insert,
    Replace,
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

    pub fn text(&self) -> String {
        self.buf.text()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn mode(&self) -> EditMode {
        self.mode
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
            EditMode::Normal => self.normal(key),
            EditMode::Insert | EditMode::Replace => self.typing(key),
        }
    }

    /// Leaves INSERT or REPLACE as Esc does. Used when the app takes Esc first
    /// (a mapping such as `jk`, or Esc pressed on the command line).
    pub fn escape(&mut self) {
        match self.mode {
            EditMode::Normal => self.cancel_pending(),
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
            (KeyCode::Left, false) => self.cursor.col = self.cursor.col.saturating_sub(1),
            (KeyCode::Right, false) => self.cursor.col = (self.cursor.col + 1).min(line_len),
            (KeyCode::Home, false) => self.cursor.col = 0,
            (KeyCode::End, false) => self.cursor.col = line_len,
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
        let Some(change) = &self.recording else {
            return;
        };
        // The keys typed, without the Esc that ended them.
        let end = change.keys.len().saturating_sub(1);
        let typed: Vec<Key> = change.keys[self.typed_from.min(end)..end].to_vec();
        let recording = self.recording.take();
        for _ in 1..count {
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
