//! NORMAL mode: vim's command grammar for one line of text.
//!
//! A command is `[count] [operator [count]] motion`, or `[count] command`:
//! `3x`, `dw`, `c2e`, `ciw`, `fe`, `r`, `~`. Keys collect in [`Pending`] until they
//! make a whole command; the statusline shows them meanwhile (vim's showcmd).
//!
//! [`NORMAL_KEYS`] and [`INSERT_KEYS`] list what this file understands, for `:help`.
//! A test feeds every entry through the editor, so the list can't promise a key that
//! doesn't work.

use crossterm::event::KeyCode;

use super::motion::{self, Find};
use super::{EditMode, Editor, Outcome, Pos};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// `f t F T`: the character to find.
    Find(Find),
    /// `r`: the replacement.
    Replace,
    /// `di`, `ca` …: the object (`w`).
    Object { around: bool },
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

/// Where a motion lands, and whether the character there is part of the range
/// (`e`, `f`, `$` are inclusive; `w`, `b`, `h` are not).
struct Target {
    pos: Pos,
    inclusive: bool,
}

impl Editor {
    pub(super) fn normal(&mut self, key: Key) -> Outcome {
        self.pending.keys.push(key);
        if !self.pending.is_count_digit(key) {
            self.pending.change_keys.push(key);
        }
        let outcome = self.step(key);
        if outcome != Outcome::Pending {
            self.pending = Pending::default();
        }
        outcome
    }

    /// One key of a NORMAL command. Returns `Pending` while more keys are needed.
    fn step(&mut self, key: Key) -> Outcome {
        if key == Key::ESC {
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
                // dd, cc: the whole line.
                Some('d') if op == Op::Delete => self.whole_line(op),
                Some('c') if op == Op::Change => self.whole_line(op),
                Some('i') => self.wait(Wait::Object { around: false }),
                Some('a') => self.wait(Wait::Object { around: true }),
                Some('f') => self.wait(Wait::Find(Find::To)),
                Some('t') => self.wait(Wait::Find(Find::Till)),
                Some('F') => self.wait(Wait::Find(Find::BackTo)),
                Some('T') => self.wait(Wait::Find(Find::BackTill)),
                _ => match self.motion(key, count, Some(op)) {
                    Some(target) => self.apply(op, target),
                    None => Outcome::Unhandled,
                },
            };
        }

        match (ch, key.code, key.ctrl) {
            (Some('d'), ..) => self.operator(Op::Delete),
            (Some('c'), ..) => self.operator(Op::Change),
            (Some('f'), ..) => self.wait(Wait::Find(Find::To)),
            (Some('t'), ..) => self.wait(Wait::Find(Find::Till)),
            (Some('F'), ..) => self.wait(Wait::Find(Find::BackTo)),
            (Some('T'), ..) => self.wait(Wait::Find(Find::BackTill)),
            (Some('r'), ..) => self.wait(Wait::Replace),
            (Some('x'), ..) => self.delete_chars(count, false),
            (Some('X'), ..) => self.delete_chars(count, true),
            (Some('s'), ..) => {
                let target = self.right_of_cursor(count);
                self.apply(Op::Change, target)
            }
            (Some('S'), ..) => self.whole_line(Op::Change),
            (Some('D'), ..) => self.through_line_end(Op::Delete),
            (Some('C'), ..) => self.through_line_end(Op::Change),
            (Some('~'), ..) => self.toggle_case(count),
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
            _ => match self.motion(key, count, None) {
                Some(target) => {
                    self.cursor = target.pos;
                    self.clamp_normal();
                    Outcome::Done
                }
                None => Outcome::Unhandled,
            },
        }
    }

    fn wait(&mut self, wait: Wait) -> Outcome {
        self.pending.wait = Some(wait);
        Outcome::Pending
    }

    fn operator(&mut self, op: Op) -> Outcome {
        self.pending.op = Some(op);
        Outcome::Pending
    }

    /// The key after `f`, `r` or `i`/`a` (in `diw`).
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
                let target = Target {
                    pos,
                    inclusive: kind.forward(),
                };
                match self.pending.op {
                    Some(op) => self.apply(op, target),
                    None => {
                        self.cursor = target.pos;
                        Outcome::Done
                    }
                }
            }
            Wait::Replace => self.replace_chars(c, count),
            Wait::Object { around } => {
                if c != 'w' {
                    return Outcome::Unhandled;
                }
                let (start, end) = motion::word_object(&self.buf, self.cursor, around);
                self.cursor = start;
                let op = self.pending.op.expect("objects only follow an operator");
                self.apply(
                    op,
                    Target {
                        pos: end,
                        inclusive: false,
                    },
                )
            }
        }
    }

    /// Where a motion key goes from the cursor. `None` if it isn't a motion, or it
    /// can't move (which cancels an operator, as in vim).
    fn motion(&mut self, key: Key, count: usize, op: Option<Op>) -> Option<Target> {
        let line = self.cursor.line;
        let len = self.buf.line_len(line);
        let exclusive = |pos| {
            Some(Target {
                pos,
                inclusive: false,
            })
        };
        let inclusive = |pos| {
            Some(Target {
                pos,
                inclusive: true,
            })
        };
        match (key.char(), key.code) {
            (Some('h'), _) | (_, KeyCode::Left) | (_, KeyCode::Backspace) => {
                if self.cursor.col == 0 {
                    return None;
                }
                exclusive(Pos::new(line, self.cursor.col.saturating_sub(count)))
            }
            (Some('l'), _) | (Some(' '), _) | (_, KeyCode::Right) => {
                if self.cursor.col + 1 >= len && op.is_none() {
                    return None;
                }
                exclusive(Pos::new(line, (self.cursor.col + count).min(len)))
            }
            (Some('0'), _) | (_, KeyCode::Home) => exclusive(Pos::new(line, 0)),
            (Some('^'), _) => exclusive(motion::first_non_blank(&self.buf, line)),
            (Some('$'), _) | (_, KeyCode::End) => inclusive(Pos::new(line, len.saturating_sub(1))),
            // Capitals (`W`, `E`, `B`) move by WORDs: anything between blanks.
            (Some(c @ ('w' | 'W')), _) => {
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
                    return inclusive(end);
                }
                let mut pos = motion::word_forward(&self.buf, self.cursor, count, big);
                // dw on the last word of a line stops at the line's end.
                if op.is_some() && pos.line > line {
                    pos = Pos::new(line, len);
                }
                exclusive(pos)
            }
            // With an operator, `e` on the last word ends where the cursor is (`de` on
            // the last letter deletes it); on its own it can't move.
            (Some(c @ ('e' | 'E')), _) => {
                match motion::word_end(&self.buf, self.cursor, count, c == 'E') {
                    Some(end) => inclusive(end),
                    None if op.is_some() => inclusive(self.cursor),
                    None => None,
                }
            }
            (Some(c @ ('b' | 'B')), _) => {
                exclusive(motion::word_back(&self.buf, self.cursor, count, c == 'B')?)
            }
            (Some(';'), _) | (Some(','), _) => {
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
                Some(Target {
                    pos,
                    inclusive: kind.forward(),
                })
            }
            _ => None,
        }
    }

    /// Applies an operator from the cursor to `target`.
    fn apply(&mut self, op: Op, target: Target) -> Outcome {
        let (mut start, mut end) = if target.pos < self.cursor {
            (target.pos, self.cursor)
        } else {
            (self.cursor, target.pos)
        };
        if target.inclusive {
            end.col = (end.col + 1).min(self.buf.line_len(end.line));
        }
        start = self.buf.clamp(start);
        self.begin_change();
        self.buf.delete(start, end);
        self.cursor = start;
        self.after_delete(op)
    }

    fn after_delete(&mut self, op: Op) -> Outcome {
        match op {
            Op::Delete => {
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

    /// `dd`, `cc`, `S`: the whole line's text (one line: the buffer stays one line).
    fn whole_line(&mut self, op: Op) -> Outcome {
        let line = self.cursor.line;
        let len = self.buf.line_len(line);
        self.begin_change();
        self.buf.delete(Pos::new(line, 0), Pos::new(line, len));
        self.cursor = Pos::new(line, 0);
        self.after_delete(op)
    }

    /// `D`, `C`.
    fn through_line_end(&mut self, op: Op) -> Outcome {
        let len = self.buf.line_len(self.cursor.line);
        self.apply(
            op,
            Target {
                pos: Pos::new(self.cursor.line, len),
                inclusive: false,
            },
        )
    }

    /// `count` characters from the cursor, as a target for `s`.
    fn right_of_cursor(&self, count: usize) -> Target {
        let len = self.buf.line_len(self.cursor.line);
        Target {
            pos: Pos::new(self.cursor.line, (self.cursor.col + count).min(len)),
            inclusive: false,
        }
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
        self.buf.delete(Pos::new(line, start), Pos::new(line, end));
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
        for col in self.cursor.col..end {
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
        self.cursor.col = end;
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
