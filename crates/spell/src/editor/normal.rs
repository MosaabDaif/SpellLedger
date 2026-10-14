//! NORMAL and VISUAL modes: vim's command grammar.
//!
//! A command is `[count] [operator [count]] motion`, or `[count] command`:
//! `3x`, `dw`, `c2e`, `ciw`, `fe`, `r`, `~`, `yy`, `p`. Keys collect in [`Pending`]
//! until they make a whole command; the statusline shows them meanwhile (vim's
//! showcmd). In VISUAL (`v`, `V`) motions move one end of the selection and `d`, `c`,
//! `y` or `~` act on it.
//!
//! The answer boxes have one line; the writing editor has many, and only it takes the
//! line keys (`j`, `k`, `o`, `J` …). Motions such as `j` are linewise: `dj` deletes
//! two whole lines.
//!
//! [`NORMAL_KEYS`] and the other tables list what this file understands, for `:help`.
//! A test feeds every entry through the editor, so the lists can't promise a key that
//! doesn't work.

use crossterm::event::KeyCode;

use super::motion::{self, Find};
use super::{EditMode, Editor, Outcome, Pos, Register};
use crate::key::Key;

/// Every NORMAL-mode editing key, as `:help` shows it.
pub const NORMAL_KEYS: &[(&str, &str)] = &[
    ("h l", "left, right"),
    ("w b e", "next word, word back, end of word"),
    (
        "W B E",
        "the same by WORDs: only blanks split them (it's, a-lot)",
    ),
    ("0 ^ $", "start, first letter, end"),
    ("f t F T", "find a letter on the line (t: just before it)"),
    ("; ,", "repeat the last find, forwards or backwards"),
    ("x X", "delete the letter under or before the cursor"),
    ("r", "replace one letter"),
    ("s S", "replace the letter / the whole line, then type"),
    ("~", "switch upper and lower case"),
    ("d{motion}", "delete: dw, de, d$, dfe, diw, dd"),
    (
        "c{motion}",
        "change (delete, then type): cw, ce, c$, ciw, cc",
    ),
    ("D C", "delete / change to the end"),
    (
        "y{motion}",
        "yank (copy) into the editor's own register: yw, yiw, yy",
    ),
    (
        "p P",
        "put what was yanked or deleted, after / before the cursor",
    ),
    ("v V", "select letters / whole lines (VISUAL)"),
    ("i a I A", "type before, after, at the start, at the end"),
    ("R", "type over letters (REPLACE)"),
    ("u Ctrl-r", "undo, redo"),
    (".", "repeat the last change"),
    ("3x 2w d2w", "a count repeats a command or motion"),
];

/// INSERT-mode editing keys, as `:help` shows them.
pub const INSERT_KEYS: &[(&str, &str)] = &[
    ("Backspace Ctrl-h", "delete the letter before the cursor"),
    ("Ctrl-w", "delete the word before the cursor"),
    ("Ctrl-u", "delete everything before the cursor"),
    ("Del", "delete the letter under the cursor"),
    ("← → Home End", "move the cursor"),
];

/// The writing editor's NORMAL keys for lines, on top of [`NORMAL_KEYS`].
pub const WRITING_KEYS: &[(&str, &str)] = &[
    ("j k", "down, up a line"),
    ("gg G", "first line, last line (5G: line 5)"),
    ("{ }", "paragraph back, forward"),
    ("Ctrl-d Ctrl-u", "half a screen down, up"),
    ("o O", "open a line below / above, and type"),
    ("J", "join the next line onto this one"),
    ("dd cc yy", "whole lines: 3dd, dj, yG"),
    ("Y", "yank the line"),
];

/// The writing editor's INSERT keys, on top of [`INSERT_KEYS`].
pub const WRITING_INSERT_KEYS: &[(&str, &str)] =
    &[("Enter", "a new line"), ("↑ ↓", "a line up, down")];

/// VISUAL-mode keys (`v`, `V`).
pub const VISUAL_KEYS: &[(&str, &str)] = &[
    ("h j k l w b e $", "any motion moves the free end"),
    ("iw aw", "select the word"),
    ("o", "go to the other end"),
    ("d x", "delete the selection"),
    ("c", "change it: delete, then type"),
    ("y", "yank it"),
    ("~", "switch its case"),
    ("v V", "switch between letters and lines, or back to NORMAL"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// `f t F T`: the character to find.
    Find(Find),
    /// `r`: the replacement.
    Replace,
    /// `di`, `ca`, `vi` …: the object (`w`).
    Object { around: bool },
    /// `g`: the second key of `gg`.
    G,
}

/// The command being typed.
#[derive(Clone, Debug, Default)]
pub(super) struct Pending {
    count: Option<usize>,
    op: Option<Op>,
    /// A count typed after the operator: `d2w`. Multiplies the first one.
    op_count: Option<usize>,
    wait: Option<Wait>,
    /// Every key so far, shown in the statusline.
    pub(super) keys: Vec<Key>,
    /// The same keys without the count digits: what `.` replays, with whatever
    /// count it's given (`d3w` then `2.` is `2dw`, as in vim).
    change_keys: Vec<Key>,
}

/// Counts stop here: enough for any line, and far from overflowing.
const MAX_COUNT: usize = 9_999;

impl Pending {
    pub(super) fn awaits_replacement(&self) -> bool {
        self.wait == Some(Wait::Replace)
    }

    fn count(&self) -> usize {
        self.count
            .unwrap_or(1)
            .saturating_mul(self.op_count.unwrap_or(1))
            .min(MAX_COUNT)
    }

    /// The command as `.` will replay it.
    pub(super) fn change(&self) -> super::Change {
        super::Change {
            count: self.has_count().then(|| self.count()),
            keys: self.change_keys.clone(),
        }
    }

    /// Whether `key` is a count digit here: 1-9, or 0 after another digit.
    fn is_count_digit(&self, key: Key) -> bool {
        let slot = if self.op.is_some() {
            self.op_count
        } else {
            self.count
        };
        self.wait.is_none()
            && key
                .char()
                .and_then(|c| c.to_digit(10))
                .is_some_and(|d| d != 0 || slot.is_some())
    }

    fn has_count(&self) -> bool {
        self.count.is_some() || self.op_count.is_some()
    }
}

/// Where a motion lands, and how an operator takes it.
#[derive(Clone, Copy)]
struct Target {
    pos: Pos,
    /// The character there is part of the range (`e`, `f`, `$`; not `w`, `b`, `h`).
    inclusive: bool,
    /// Whole lines (`j`, `k`, `G`, `gg`): `dj` deletes two lines.
    linewise: bool,
    /// `j`, `k` and friends keep aiming at the same column.
    vertical: bool,
}

impl Target {
    fn exclusive(pos: Pos) -> Target {
        Target {
            pos,
            inclusive: false,
            linewise: false,
            vertical: false,
        }
    }

    fn inclusive(pos: Pos) -> Target {
        Target {
            inclusive: true,
            ..Target::exclusive(pos)
        }
    }

    fn lines(pos: Pos, vertical: bool) -> Target {
        Target {
            linewise: true,
            vertical,
            ..Target::exclusive(pos)
        }
    }
}

impl Editor {
    pub(super) fn normal(&mut self, key: Key) -> Outcome {
        self.pending.keys.push(key);
        if !self.pending.is_count_digit(key) {
            self.pending.change_keys.push(key);
        }
        self.keep_want = false;
        let outcome = self.step(key);
        if outcome != Outcome::Pending {
            self.pending = Pending::default();
            // Only `j`, `k` and friends (and `$`) carry the column on: after any other
            // command, the next `j` aims at where the cursor is.
            if !self.keep_want {
                self.want_col = None;
            }
        }
        outcome
    }

    fn is_visual(&self) -> bool {
        matches!(self.mode, EditMode::Visual | EditMode::VisualLine)
    }

    /// One key of a NORMAL or VISUAL command. Returns `Pending` while more keys are
    /// needed.
    fn step(&mut self, key: Key) -> Outcome {
        if key == Key::ESC {
            if self.is_visual() {
                self.mode = EditMode::Normal;
            }
            return Outcome::Done;
        }
        if let Some(wait) = self.pending.wait.take() {
            return self.finish_wait(wait, key);
        }
        let ch = key.char();
        // Counts: 1-9 start one, 0 continues one (on its own, 0 is a motion).
        if let Some(d) = ch.and_then(|c| c.to_digit(10)) {
            let slot = if self.pending.op.is_some() {
                &mut self.pending.op_count
            } else {
                &mut self.pending.count
            };
            if d != 0 || slot.is_some() {
                *slot = Some((slot.unwrap_or(0) * 10 + d as usize).min(MAX_COUNT));
                return Outcome::Pending;
            }
        }
        let count = self.pending.count();

        if let Some(op) = self.pending.op {
            return match ch {
                // dd, cc, yy: whole lines.
                Some('d') if op == Op::Delete => self.whole_lines(op, count),
                Some('c') if op == Op::Change => self.whole_lines(op, count),
                Some('y') if op == Op::Yank => self.whole_lines(op, count),
                Some('i') => self.wait(Wait::Object { around: false }),
                Some('a') => self.wait(Wait::Object { around: true }),
                Some('f') => self.wait(Wait::Find(Find::To)),
                Some('t') => self.wait(Wait::Find(Find::Till)),
                Some('F') => self.wait(Wait::Find(Find::BackTo)),
                Some('T') => self.wait(Wait::Find(Find::BackTill)),
                Some('g') => self.wait(Wait::G),
                _ => match self.motion(key, count, Some(op)) {
                    Some(target) => self.apply(op, target),
                    None => Outcome::Unhandled,
                },
            };
        }

        if self.is_visual() {
            return self.visual_step(key, count);
        }

        match (ch, key.code, key.ctrl) {
            (Some('d'), ..) => self.operator(Op::Delete),
            (Some('c'), ..) => self.operator(Op::Change),
            (Some('y'), ..) => self.operator(Op::Yank),
            (Some('f'), ..) => self.wait(Wait::Find(Find::To)),
            (Some('t'), ..) => self.wait(Wait::Find(Find::Till)),
            (Some('F'), ..) => self.wait(Wait::Find(Find::BackTo)),
            (Some('T'), ..) => self.wait(Wait::Find(Find::BackTill)),
            (Some('r'), ..) => self.wait(Wait::Replace),
            (Some('g'), ..) => self.wait(Wait::G),
            (Some('x'), ..) => self.delete_chars(count, false),
            (Some('X'), ..) => self.delete_chars(count, true),
            (Some('s'), ..) => {
                let target = self.right_of_cursor(count);
                self.apply(Op::Change, target)
            }
            (Some('S'), ..) => self.whole_lines(Op::Change, count),
            (Some('Y'), ..) => self.whole_lines(Op::Yank, count),
            (Some('D'), ..) => self.through_line_end(Op::Delete),
            (Some('C'), ..) => self.through_line_end(Op::Change),
            (Some('~'), ..) => self.toggle_case(count),
            (Some('p'), ..) => self.put(true, count),
            (Some('P'), ..) => self.put(false, count),
            (Some('v'), ..) => self.start_visual(EditMode::Visual),
            (Some('V'), ..) => self.start_visual(EditMode::VisualLine),
            (Some('o'), ..) if self.multi => self.open_line(true, count),
            (Some('O'), ..) if self.multi => self.open_line(false, count),
            (Some('J'), ..) if self.multi => self.join_lines(count),
            (Some('i'), ..) => self.insert_at(self.cursor.col, EditMode::Insert),
            (Some('a'), ..) => {
                let len = self.buf.line_len(self.cursor.line);
                self.insert_at((self.cursor.col + 1).min(len), EditMode::Insert)
            }
            (Some('I'), ..) => {
                let col = motion::first_non_blank(&self.buf, self.cursor.line).col;
                self.insert_at(col, EditMode::Insert)
            }
            (Some('A'), ..) => {
                let len = self.buf.line_len(self.cursor.line);
                self.insert_at(len, EditMode::Insert)
            }
            (Some('R'), ..) => self.insert_at(self.cursor.col, EditMode::Replace),
            (Some('u'), ..) => {
                self.undo(count);
                Outcome::Done
            }
            (_, KeyCode::Char('r'), true) => {
                self.redo(count);
                Outcome::Done
            }
            (Some('.'), ..) => self.repeat_change(),
            _ => self.move_by(key, count),
        }
    }

    /// A motion on its own: the cursor goes there.
    fn move_by(&mut self, key: Key, count: usize) -> Outcome {
        let Some(target) = self.motion(key, count, None) else {
            return Outcome::Unhandled;
        };
        self.go_to(target);
        // `$` then `j`: the end of every line, as in vim.
        if key.char() == Some('$') || key.code == KeyCode::End {
            self.want_col = Some(usize::MAX);
            self.keep_want = true;
        }
        Outcome::Done
    }

    fn go_to(&mut self, target: Target) {
        if target.vertical {
            self.want_col = Some(self.want_col.unwrap_or(self.cursor.col));
            self.keep_want = true;
        } else {
            self.want_col = None;
        }
        self.cursor = target.pos;
        self.clamp_normal();
    }

    fn wait(&mut self, wait: Wait) -> Outcome {
        self.pending.wait = Some(wait);
        Outcome::Pending
    }

    fn operator(&mut self, op: Op) -> Outcome {
        self.pending.op = Some(op);
        Outcome::Pending
    }

    /// The key after `f`, `r`, `g` or `i`/`a` (in `diw`, `viw`).
    fn finish_wait(&mut self, wait: Wait, key: Key) -> Outcome {
        let Some(c) = key.char() else {
            return Outcome::Unhandled;
        };
        let count = self.pending.count();
        match wait {
            Wait::Find(kind) => {
                self.last_find = Some((kind, c));
                let Some(pos) = motion::find(&self.buf, self.cursor, kind, c, count) else {
                    return Outcome::Done;
                };
                let target = if kind.forward() {
                    Target::inclusive(pos)
                } else {
                    Target::exclusive(pos)
                };
                match self.pending.op {
                    Some(op) => self.apply(op, target),
                    None => {
                        self.go_to(target);
                        Outcome::Done
                    }
                }
            }
            Wait::Replace => self.replace_chars(c, count),
            Wait::G => {
                if c != 'g' {
                    return Outcome::Unhandled;
                }
                // gg: the first line, or line `count` (5gg).
                let line = if self.pending.has_count() {
                    count - 1
                } else {
                    0
                };
                let target = self.line_target(line);
                match self.pending.op {
                    Some(op) => self.apply(op, target),
                    None => {
                        self.go_to(target);
                        Outcome::Done
                    }
                }
            }
            Wait::Object { around } => {
                if c != 'w' {
                    return Outcome::Unhandled;
                }
                let (start, end) = motion::word_object(&self.buf, self.cursor, around);
                if self.is_visual() {
                    // viw: select the word.
                    self.anchor = start;
                    self.cursor = Pos::new(end.line, end.col.saturating_sub(1));
                    return Outcome::Done;
                }
                self.cursor = start;
                let op = self
                    .pending
                    .op
                    .expect("objects only follow an operator or v");
                self.apply(op, Target::exclusive(end))
            }
        }
    }

    /// `G`, `gg`: a line, as a linewise target on its first letter.
    fn line_target(&self, line: usize) -> Target {
        let line = line.min(self.buf.line_count() - 1);
        Target::lines(motion::first_non_blank(&self.buf, line), false)
    }

    /// Where a motion key goes from the cursor. `None` if it isn't a motion, or it
    /// can't move (which cancels an operator, as in vim).
    fn motion(&mut self, key: Key, count: usize, op: Option<Op>) -> Option<Target> {
        let line = self.cursor.line;
        let len = self.buf.line_len(line);
        let last_line = self.buf.line_count() - 1;
        let want = self.want_col.unwrap_or(self.cursor.col);
        match (key.char(), key.code, key.ctrl) {
            (_, KeyCode::Char('d' | 'u'), true) if self.multi && op.is_none() => {
                let half = self.page / 2;
                let to = if key.code == KeyCode::Char('d') {
                    (line + half * count).min(last_line)
                } else {
                    line.saturating_sub(half * count)
                };
                (to != line).then(|| Target::lines(Pos::new(to, want), true))
            }
            (Some('j'), ..) | (_, KeyCode::Down, false) => (line < last_line)
                .then(|| Target::lines(Pos::new((line + count).min(last_line), want), true)),
            (Some('k'), ..) | (_, KeyCode::Up, false) => {
                (line > 0).then(|| Target::lines(Pos::new(line.saturating_sub(count), want), true))
            }
            (Some('G'), ..) => {
                let to = if self.pending.has_count() {
                    count - 1
                } else {
                    last_line
                };
                Some(self.line_target(to))
            }
            (Some('}'), ..) => Some(Target::exclusive(motion::paragraph_forward(
                &self.buf,
                self.cursor,
                count,
            ))),
            (Some('{'), ..) => Some(Target::exclusive(motion::paragraph_back(
                &self.buf,
                self.cursor,
                count,
            ))),
            (Some('h'), ..) | (_, KeyCode::Left, _) | (_, KeyCode::Backspace, _) => {
                if self.cursor.col == 0 {
                    return None;
                }
                Some(Target::exclusive(Pos::new(
                    line,
                    self.cursor.col.saturating_sub(count),
                )))
            }
            (Some('l'), ..) | (Some(' '), ..) | (_, KeyCode::Right, _) => {
                if self.cursor.col + 1 >= len && op.is_none() {
                    return None;
                }
                Some(Target::exclusive(Pos::new(
                    line,
                    (self.cursor.col + count).min(len),
                )))
            }
            (Some('0'), ..) | (_, KeyCode::Home, _) => Some(Target::exclusive(Pos::new(line, 0))),
            (Some('^'), ..) => Some(Target::exclusive(motion::first_non_blank(&self.buf, line))),
            (Some('$'), ..) | (_, KeyCode::End, _) => {
                Some(Target::inclusive(Pos::new(line, len.saturating_sub(1))))
            }
            // Capitals (`W`, `E`, `B`) move by WORDs: anything between blanks.
            (Some(c @ ('w' | 'W')), ..) => {
                let big = c == 'W';
                // cw on a word changes to its end, like ce (vim's special case).
                let on_word = self
                    .buf
                    .char_at(self.cursor)
                    .is_some_and(|c| !c.is_whitespace());
                if op == Some(Op::Change) && on_word {
                    // On a word's last letter, `cw` changes just that letter.
                    let end = match (motion::at_word_end(&self.buf, self.cursor, big), count) {
                        (true, 1) => self.cursor,
                        // Past the last word: up to the end, as in vim.
                        (true, n) => motion::word_end(&self.buf, self.cursor, n - 1, big)
                            .unwrap_or(self.cursor),
                        (false, n) => {
                            motion::word_end(&self.buf, self.cursor, n, big).unwrap_or(self.cursor)
                        }
                    };
                    return Some(Target::inclusive(end));
                }
                let mut pos = motion::word_forward(&self.buf, self.cursor, count, big);
                // With an operator, a `w` that lands on the first word of a later line
                // ends at that line's start, so `dw` on a line's last word stops at its
                // end (see `apply`): vim's special case. `d3w` can still cross lines.
                if op.is_some()
                    && pos.line > line
                    && pos.col <= motion::first_non_blank(&self.buf, pos.line).col
                {
                    pos = Pos::new(pos.line, 0);
                }
                Some(Target::exclusive(pos))
            }
            // With an operator, `e` on the last word ends where the cursor is (`de` on
            // the last letter deletes it); on its own it can't move.
            (Some(c @ ('e' | 'E')), ..) => {
                match motion::word_end(&self.buf, self.cursor, count, c == 'E') {
                    Some(end) => Some(Target::inclusive(end)),
                    None if op.is_some() => Some(Target::inclusive(self.cursor)),
                    None => None,
                }
            }
            (Some(c @ ('b' | 'B')), ..) => Some(Target::exclusive(motion::word_back(
                &self.buf,
                self.cursor,
                count,
                c == 'B',
            )?)),
            (Some(';'), ..) | (Some(','), ..) => {
                let (kind, c) = self.last_find?;
                let kind = if key.char() == Some(',') {
                    kind.reversed()
                } else {
                    kind
                };
                // Repeating `t`/`T` steps past the match right next to the cursor,
                // or it would never move (vim without `;` in 'cpo').
                let from = match kind {
                    Find::Till => Pos::new(line, self.cursor.col + 1),
                    Find::BackTill => Pos::new(line, self.cursor.col.saturating_sub(1)),
                    _ => self.cursor,
                };
                let pos = motion::find(&self.buf, from, kind, c, count)?;
                Some(if kind.forward() {
                    Target::inclusive(pos)
                } else {
                    Target::exclusive(pos)
                })
            }
            _ => None,
        }
    }

    /// Applies an operator from the cursor to `target`.
    fn apply(&mut self, op: Op, target: Target) -> Outcome {
        if target.linewise {
            let (a, b) = (self.cursor.line, target.pos.line);
            return self.lines(op, a.min(b), a.max(b));
        }
        let (mut start, mut end) = if target.pos < self.cursor {
            (target.pos, self.cursor)
        } else {
            (self.cursor, target.pos)
        };
        if target.inclusive {
            end.col = (end.col + 1).min(self.buf.line_len(end.line));
        }
        start = self.buf.clamp(start);
        // Vim's rule for a motion that ends at the start of a later line (`d}`, `dw`
        // on a line's last word): the end goes back to the end of the line before.
        // From the start of a line, the operator takes whole lines instead.
        if !target.inclusive && end.col == 0 && end.line > start.line {
            if start.col <= motion::first_non_blank(&self.buf, start.line).col {
                return self.lines(op, start.line, end.line - 1);
            }
            end = Pos::new(end.line - 1, self.buf.line_len(end.line - 1));
        }
        if op == Op::Yank {
            self.register = Some(Register::Chars(self.buf.text_range(start, end)));
            self.cursor = start;
            self.clamp_normal();
            return Outcome::Done;
        }
        self.begin_change();
        let removed = self.buf.delete(start, end);
        self.keep_deleted(Register::Chars(removed));
        self.cursor = start;
        self.after_delete(op)
    }

    /// What `d`, `c` and `x` remove goes in the register too, as in vim. Nothing
    /// removed leaves the register as it was.
    fn keep_deleted(&mut self, register: Register) {
        if !matches!(&register, Register::Chars(s) if s.is_empty()) {
            self.register = Some(register);
        }
    }

    fn after_delete(&mut self, op: Op) -> Outcome {
        match op {
            Op::Delete | Op::Yank => {
                self.clamp_normal();
                self.end_change();
                self.record_change();
                Outcome::Done
            }
            Op::Change => {
                self.start_typing(EditMode::Insert);
                Outcome::Done
            }
        }
    }

    /// `dd`, `cc`, `yy`, `S`, `Y`: `count` whole lines from the cursor's.
    fn whole_lines(&mut self, op: Op, count: usize) -> Outcome {
        let first = self.cursor.line;
        let last = (first + count - 1).min(self.buf.line_count() - 1);
        self.lines(op, first, last)
    }

    /// An operator on whole lines `first..=last`.
    fn lines(&mut self, op: Op, first: usize, last: usize) -> Outcome {
        let end = Pos::new(last, self.buf.line_len(last));
        let text = self.buf.text_range(Pos::new(first, 0), end);
        if op == Op::Yank {
            self.register = Some(Register::Lines(text));
            self.cursor.line = first;
            self.clamp_normal();
            return Outcome::Done;
        }
        self.begin_change();
        self.register = Some(Register::Lines(text));
        if op == Op::Delete && self.multi {
            self.buf.remove_lines(first, last);
            let line = first.min(self.buf.line_count() - 1);
            self.cursor = motion::first_non_blank(&self.buf, line);
        } else {
            // `cc` (and `dd` in a one-line box) empties the lines into one.
            self.buf.delete(Pos::new(first, 0), end);
            self.cursor = Pos::new(first, 0);
        }
        self.after_delete(op)
    }

    /// `D`, `C`.
    fn through_line_end(&mut self, op: Op) -> Outcome {
        let len = self.buf.line_len(self.cursor.line);
        self.apply(op, Target::exclusive(Pos::new(self.cursor.line, len)))
    }

    /// `count` characters from the cursor, as a target for `s`.
    fn right_of_cursor(&self, count: usize) -> Target {
        let len = self.buf.line_len(self.cursor.line);
        Target::exclusive(Pos::new(
            self.cursor.line,
            (self.cursor.col + count).min(len),
        ))
    }

    /// `x` (under and after the cursor) and `X` (before it).
    fn delete_chars(&mut self, count: usize, before: bool) -> Outcome {
        let line = self.cursor.line;
        let len = self.buf.line_len(line);
        let (start, end) = if before {
            (self.cursor.col.saturating_sub(count), self.cursor.col)
        } else {
            (self.cursor.col, (self.cursor.col + count).min(len))
        };
        if start == end {
            return Outcome::Done;
        }
        self.begin_change();
        let removed = self.buf.delete(Pos::new(line, start), Pos::new(line, end));
        self.keep_deleted(Register::Chars(removed));
        self.cursor.col = start;
        self.clamp_normal();
        self.end_change();
        self.record_change();
        Outcome::Done
    }

    /// `r`: replace `count` characters with `c`. Fails if there aren't that many.
    fn replace_chars(&mut self, c: char, count: usize) -> Outcome {
        let len = self.buf.line_len(self.cursor.line);
        if !(self.accept)(c) || self.cursor.col + count > len {
            return Outcome::Done;
        }
        self.begin_change();
        for i in 0..count {
            self.buf
                .set_char(Pos::new(self.cursor.line, self.cursor.col + i), c);
        }
        self.cursor.col += count - 1;
        self.end_change();
        self.record_change();
        Outcome::Done
    }

    /// `~`: switch the case of `count` characters and move past them.
    fn toggle_case(&mut self, count: usize) -> Outcome {
        let line = self.cursor.line;
        let len = self.buf.line_len(line);
        if len == 0 {
            return Outcome::Done;
        }
        self.begin_change();
        let end = (self.cursor.col + count).min(len);
        self.switch_case(Pos::new(line, self.cursor.col), Pos::new(line, end));
        self.cursor.col = end;
        self.clamp_normal();
        self.end_change();
        self.record_change();
        Outcome::Done
    }

    /// Switches the case of every character from `start` up to (not including) `end`.
    fn switch_case(&mut self, start: Pos, end: Pos) {
        for line in start.line..=end.line {
            let from = if line == start.line { start.col } else { 0 };
            let to = if line == end.line {
                end.col
            } else {
                self.buf.line_len(line)
            };
            for col in from..to.min(self.buf.line_len(line)) {
                let pos = Pos::new(line, col);
                let c = self.buf.char_at(pos).expect("col < len");
                let switched: String = if c.is_uppercase() {
                    c.to_lowercase().collect()
                } else {
                    c.to_uppercase().collect()
                };
                // Only one-to-one pairs: 'ß' upper-cases to "SS" and is left alone.
                let mut chars = switched.chars();
                if let (Some(s), None) = (chars.next(), chars.next()) {
                    self.buf.set_char(pos, s);
                }
            }
        }
    }

    /// `p` (after the cursor, or below its line) and `P` (before, or above).
    fn put(&mut self, after: bool, count: usize) -> Outcome {
        let Some(register) = self.register.clone() else {
            return Outcome::Done;
        };
        self.begin_change();
        match register {
            Register::Lines(text) if self.multi => {
                let at = self.cursor.line + usize::from(after);
                let text = vec![text; count].join("\n");
                self.buf.insert_lines(at, &text);
                self.cursor = motion::first_non_blank(&self.buf, at);
            }
            // A one-line box puts lines as text.
            Register::Lines(text) | Register::Chars(text) => {
                let text = if self.multi {
                    text
                } else {
                    text.chars()
                        .map(|c| if c == '\n' { ' ' } else { c })
                        .filter(|&c| (self.accept)(c))
                        .collect()
                };
                let len = self.buf.line_len(self.cursor.line);
                let col = if after && len > 0 {
                    self.cursor.col + 1
                } else {
                    self.cursor.col
                };
                let end = self.buf.insert_text(
                    Pos::new(self.cursor.line, col.min(len)),
                    &text.repeat(count),
                );
                // On the last character put, as in vim.
                self.cursor = Pos::new(end.line, end.col.saturating_sub(1));
            }
        }
        self.clamp_normal();
        self.end_change();
        self.record_change();
        Outcome::Done
    }

    /// `o`, `O`: a new line below or above, typing in it.
    fn open_line(&mut self, below: bool, count: usize) -> Outcome {
        self.begin_change();
        let at = self.cursor.line + usize::from(below);
        self.buf.insert_lines(at, "");
        self.cursor = Pos::new(at, 0);
        self.insert_count = count;
        self.repeat_on_new_line = true;
        self.start_typing(EditMode::Insert);
        Outcome::Done
    }

    /// `J`: joins `count` lines (at least two) with one space between them.
    fn join_lines(&mut self, count: usize) -> Outcome {
        let line = self.cursor.line;
        let joins = count.saturating_sub(1).max(1);
        if line + 1 >= self.buf.line_count() {
            return Outcome::Done;
        }
        self.begin_change();
        for _ in 0..joins {
            if line + 1 >= self.buf.line_count() {
                break;
            }
            let end = Pos::new(line, self.buf.line_len(line));
            let next = motion::first_non_blank(&self.buf, line + 1);
            let next_empty = next.col == self.buf.line_len(line + 1);
            self.buf.delete(end, next);
            let ends_blank = end.col > 0
                && self
                    .buf
                    .char_at(Pos::new(line, end.col - 1))
                    .is_some_and(char::is_whitespace);
            if !next_empty && !ends_blank && end.col > 0 {
                self.buf.insert(end, ' ');
            }
            self.cursor = end;
        }
        self.clamp_normal();
        self.end_change();
        self.record_change();
        Outcome::Done
    }

    fn insert_at(&mut self, col: usize, mode: EditMode) -> Outcome {
        self.begin_change();
        self.cursor.col = col;
        self.insert_count = self.pending.count();
        self.start_typing(mode);
        Outcome::Done
    }

    // VISUAL.

    fn start_visual(&mut self, mode: EditMode) -> Outcome {
        self.anchor = self.cursor;
        self.mode = mode;
        Outcome::Done
    }

    /// A key in VISUAL: an action on the selection, or a motion that moves its free end.
    fn visual_step(&mut self, key: Key, count: usize) -> Outcome {
        let lines = self.mode == EditMode::VisualLine;
        match key.char() {
            Some('d' | 'x') => self.on_selection(Op::Delete),
            Some('c' | 's') => self.on_selection(Op::Change),
            Some('y') => self.on_selection(Op::Yank),
            Some('~') => {
                let (start, end) = self.selection_range();
                self.begin_change();
                self.switch_case(start, end);
                self.cursor = start;
                self.mode = EditMode::Normal;
                self.clamp_normal();
                self.end_change();
                Outcome::Done
            }
            Some('o') => {
                std::mem::swap(&mut self.anchor, &mut self.cursor);
                Outcome::Done
            }
            Some('v') if !lines => self.leave_visual(),
            Some('V') if lines => self.leave_visual(),
            Some('v') => self.start_visual_keeping_anchor(EditMode::Visual),
            Some('V') => self.start_visual_keeping_anchor(EditMode::VisualLine),
            Some('i') => self.wait(Wait::Object { around: false }),
            Some('a') => self.wait(Wait::Object { around: true }),
            Some('f') => self.wait(Wait::Find(Find::To)),
            Some('t') => self.wait(Wait::Find(Find::Till)),
            Some('F') => self.wait(Wait::Find(Find::BackTo)),
            Some('T') => self.wait(Wait::Find(Find::BackTill)),
            Some('g') => self.wait(Wait::G),
            _ => self.move_by(key, count),
        }
    }

    fn leave_visual(&mut self) -> Outcome {
        self.mode = EditMode::Normal;
        Outcome::Done
    }

    fn start_visual_keeping_anchor(&mut self, mode: EditMode) -> Outcome {
        self.mode = mode;
        Outcome::Done
    }

    /// The selection as a range: from its first position up to (not including) the
    /// end. Whole lines for `V`.
    fn selection_range(&self) -> (Pos, Pos) {
        let (a, b, lines) = self.selection().expect("in VISUAL");
        if lines {
            (
                Pos::new(a.line, 0),
                Pos::new(b.line, self.buf.line_len(b.line)),
            )
        } else {
            let end = Pos::new(b.line, (b.col + 1).min(self.buf.line_len(b.line)));
            (a, end)
        }
    }

    /// `d`, `c`, `y` in VISUAL. Not repeated by `.`: a selection isn't keys.
    fn on_selection(&mut self, op: Op) -> Outcome {
        let (a, b, lines) = self.selection().expect("in VISUAL");
        let (start, end) = self.selection_range();
        let last_change = self.last_change.clone();
        self.mode = EditMode::Normal;
        let outcome = if lines {
            self.lines(op, a.line, b.line)
        } else {
            self.cursor = start;
            self.apply(op, Target::exclusive(end))
        };
        self.last_change = last_change;
        // A change typed after it isn't `.`'s either.
        if op == Op::Change {
            self.recording = None;
        }
        outcome
    }

    /// Remembers a change that is complete now (not one that went on into INSERT).
    fn record_change(&mut self) {
        self.last_change = self.pending.change();
    }

    /// `.`: replays the keys of the last change. A count given to `.` replaces the
    /// one the change was typed with.
    fn repeat_change(&mut self) -> Outcome {
        if self.last_change.keys.is_empty() {
            return Outcome::Done;
        }
        let count = if self.pending.has_count() {
            Some(self.pending.count())
        } else {
            self.last_change.count
        };
        let digits = count.map(|n| n.to_string()).unwrap_or_default();
        let keys: Vec<Key> = digits
            .chars()
            .map(Key::plain)
            .chain(self.last_change.keys.iter().copied())
            .collect();
        self.pending = Pending::default();
        for key in keys {
            self.handle(key);
        }
        Outcome::Done
    }
}
