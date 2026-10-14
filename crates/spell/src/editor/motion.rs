//! Motions and text objects: where `w`, `e`, `b`, `f`, `iw` and friends go.
//!
//! All pure functions over a [`Buffer`]. Positions run through the text in reading
//! order; the end of each line counts as a blank (a line break), so word motions
//! cross lines the way vim's do once the buffer has more than one line.

use super::buffer::{Buffer, Pos};

/// Vim's three kinds of character for word motions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Blank,
    /// Letters, digits and `_` (vim's default 'iskeyword').
    Word,
    /// Anything else that isn't blank: `'`, `-`, `.` …
    Punct,
}

fn class_of(c: Option<char>) -> Class {
    match c {
        None => Class::Blank,
        Some(c) if c.is_whitespace() => Class::Blank,
        Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
        Some(_) => Class::Punct,
    }
}

/// The class at `pos`. For WORDs (`big`: `W`, `B`, `E`) punctuation counts as part of
/// the word, so only blanks separate them: `it's` and `a-lot` are one WORD each.
fn class_at(buf: &Buffer, pos: Pos, big: bool) -> Class {
    match class_of(buf.char_at(pos)) {
        Class::Punct if big => Class::Word,
        class => class,
    }
}

/// The next position in reading order. A line's end (col == len) is a position of its
/// own: the line break, or the end of the buffer on the last line.
fn next(buf: &Buffer, pos: Pos) -> Option<Pos> {
    if pos.col < buf.line_len(pos.line) {
        Some(Pos::new(pos.line, pos.col + 1))
    } else if pos.line + 1 < buf.line_count() {
        Some(Pos::new(pos.line + 1, 0))
    } else {
        None
    }
}

fn prev(buf: &Buffer, pos: Pos) -> Option<Pos> {
    if pos.col > 0 {
        Some(Pos::new(pos.line, pos.col - 1))
    } else if pos.line > 0 {
        Some(Pos::new(pos.line - 1, buf.line_len(pos.line - 1)))
    } else {
        None
    }
}

/// `w` (`W` when `big`): the start of the `count`th next word, or the end of the buffer.
pub fn word_forward(buf: &Buffer, mut pos: Pos, count: usize, big: bool) -> Pos {
    for _ in 0..count {
        let start = class_at(buf, pos, big);
        if start != Class::Blank {
            while class_at(buf, pos, big) == start {
                match next(buf, pos) {
                    Some(n) => pos = n,
                    None => return pos,
                }
            }
        }
        while class_at(buf, pos, big) == Class::Blank {
            match next(buf, pos) {
                Some(n) => pos = n,
                None => return pos,
            }
        }
    }
    pos
}

/// `e` (`E`): the last character of the `count`th word ending after `pos`.
/// `None` if there's no word ahead to move to.
pub fn word_end(buf: &Buffer, mut pos: Pos, count: usize, big: bool) -> Option<Pos> {
    let start = pos;
    'words: for _ in 0..count {
        let Some(mut p) = next(buf, pos) else {
            break;
        };
        while class_at(buf, p, big) == Class::Blank {
            match next(buf, p) {
                Some(n) => p = n,
                None => break 'words,
            }
        }
        let class = class_at(buf, p, big);
        while let Some(n) = next(buf, p)
            && class_at(buf, n, big) == class
        {
            p = n;
        }
        pos = p;
    }
    // Fewer words than the count: as far as it got, as in vim.
    (pos != start).then_some(pos)
}

/// `b` (`B`): the start of the `count`th word before `pos`. `None` at the very start.
pub fn word_back(buf: &Buffer, mut pos: Pos, count: usize, big: bool) -> Option<Pos> {
    let start = pos;
    for _ in 0..count {
        let Some(p) = prev(buf, pos) else {
            break;
        };
        pos = p;
        while class_at(buf, pos, big) == Class::Blank {
            match prev(buf, pos) {
                Some(p) => pos = p,
                None => break,
            }
        }
        let class = class_at(buf, pos, big);
        while let Some(p) = prev(buf, pos)
            && class_at(buf, p, big) == class
        {
            pos = p;
        }
    }
    (pos != start).then_some(pos)
}

/// True if `pos` is on the last character of a word (or of a run of punctuation).
pub fn at_word_end(buf: &Buffer, pos: Pos, big: bool) -> bool {
    let here = class_at(buf, pos, big);
    here != Class::Blank && class_at(buf, Pos::new(pos.line, pos.col + 1), big) != here
}

/// `^`: the first non-blank character of the line (its end if it's all blank).
pub fn first_non_blank(buf: &Buffer, line: usize) -> Pos {
    let col = buf
        .line(line)
        .iter()
        .position(|c| !c.is_whitespace())
        .unwrap_or(buf.line_len(line));
    Pos::new(line, col)
}

/// A line with nothing but blanks: it separates paragraphs.
fn is_blank_line(buf: &Buffer, line: usize) -> bool {
    buf.line(line).iter().all(|c| c.is_whitespace())
}

/// `}`: the blank line after the `count`th paragraph, or the end of the text.
pub fn paragraph_forward(buf: &Buffer, pos: Pos, count: usize) -> Pos {
    let last = buf.line_count() - 1;
    let mut line = pos.line;
    for _ in 0..count {
        while line < last && is_blank_line(buf, line) {
            line += 1;
        }
        while line < last && !is_blank_line(buf, line) {
            line += 1;
        }
    }
    if is_blank_line(buf, line) && line != pos.line {
        Pos::new(line, 0)
    } else {
        Pos::new(last, buf.line_len(last))
    }
}

/// `{`: the blank line before the `count`th paragraph back, or the start.
pub fn paragraph_back(buf: &Buffer, pos: Pos, count: usize) -> Pos {
    let mut line = pos.line;
    for _ in 0..count {
        while line > 0 && is_blank_line(buf, line) {
            line -= 1;
        }
        while line > 0 && !is_blank_line(buf, line) {
            line -= 1;
        }
    }
    Pos::new(line, 0)
}

/// The four ways to find a character on the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    /// `f`: onto the character.
    To,
    /// `t`: just before it.
    Till,
    /// `F`: back onto it.
    BackTo,
    /// `T`: back to just after it.
    BackTill,
}

impl Find {
    pub fn forward(self) -> bool {
        matches!(self, Find::To | Find::Till)
    }

    /// `,` searches the other way.
    pub fn reversed(self) -> Find {
        match self {
            Find::To => Find::BackTo,
            Find::Till => Find::BackTill,
            Find::BackTo => Find::To,
            Find::BackTill => Find::Till,
        }
    }
}

/// `f`, `t`, `F`, `T`: the `count`th `target` on the line. `None` if there aren't
/// that many, in which case the cursor doesn't move.
pub fn find(buf: &Buffer, pos: Pos, kind: Find, target: char, count: usize) -> Option<Pos> {
    let line = buf.line(pos.line);
    let hits: Vec<usize> = if kind.forward() {
        (pos.col + 1..line.len())
            .filter(|&c| line[c] == target)
            .collect()
    } else {
        (0..pos.col.min(line.len()))
            .rev()
            .filter(|&c| line[c] == target)
            .collect()
    };
    let col = *hits.get(count.max(1) - 1)?;
    let col = match kind {
        Find::To | Find::BackTo => col,
        Find::Till => col.checked_sub(1)?,
        Find::BackTill => col + 1,
    };
    // `t` with the target right next to it stays put, but succeeds: `dt-` there
    // deletes the letter under the cursor, as in vim.
    Some(Pos::new(pos.line, col))
}

/// `iw` and `aw`: the range (start, exclusive end) of the word under the cursor.
///
/// `iw` is the run of same-class characters (a word, punctuation, or blanks).
/// `aw` adds the blanks after it, or the blanks before it if none follow.
pub fn word_object(buf: &Buffer, pos: Pos, around: bool) -> (Pos, Pos) {
    let line = buf.line(pos.line);
    if line.is_empty() {
        return (Pos::new(pos.line, 0), Pos::new(pos.line, 0));
    }
    let at = pos.col.min(line.len() - 1);
    let class = class_of(Some(line[at]));
    let same = |c: usize| class_of(Some(line[c])) == class;
    let mut start = at;
    while start > 0 && same(start - 1) {
        start -= 1;
    }
    let mut end = at + 1;
    while end < line.len() && same(end) {
        end += 1;
    }
    if around && class == Class::Blank {
        // `aw` on blanks: the blanks and the word after them.
        if end < line.len() {
            let next = class_of(Some(line[end]));
            while end < line.len() && class_of(Some(line[end])) == next {
                end += 1;
            }
        }
    } else if around {
        let blank = |c: usize| line[c].is_whitespace();
        if end < line.len() && blank(end) {
            while end < line.len() && blank(end) {
                end += 1;
            }
        } else {
            while start > 0 && blank(start - 1) {
                start -= 1;
            }
        }
    }
    (Pos::new(pos.line, start), Pos::new(pos.line, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(col: usize) -> Pos {
        Pos::new(0, col)
    }

    fn buf(text: &str) -> Buffer {
        Buffer::from_text(text)
    }

    #[test]
    fn w_moves_to_word_starts_including_punctuation() {
        let b = buf("it's a-lot of fun");
        // i t ' s _ a - l o t _ o f _ f u n
        // 0 1 2 3 4 5 6 7 8 9 10 ...
        assert_eq!(
            word_forward(&b, at(0), 1, false),
            at(2),
            "' is its own word"
        );
        assert_eq!(word_forward(&b, at(2), 1, false), at(3));
        assert_eq!(word_forward(&b, at(3), 1, false), at(5));
        assert_eq!(word_forward(&b, at(0), 4, false), at(6));
        assert_eq!(
            word_forward(&b, at(14), 1, false),
            at(17),
            "last word: to the end"
        );
    }

    #[test]
    fn w_crosses_lines() {
        let b = buf("one\ntwo");
        assert_eq!(word_forward(&b, at(0), 1, false), Pos::new(1, 0));
    }

    #[test]
    fn e_moves_to_word_ends() {
        let b = buf("out line now");
        assert_eq!(word_end(&b, at(0), 1, false), Some(at(2)));
        assert_eq!(
            word_end(&b, at(2), 1, false),
            Some(at(7)),
            "already at an end: next one"
        );
        assert_eq!(word_end(&b, at(0), 3, false), Some(at(11)));
        assert_eq!(word_end(&b, at(11), 1, false), None);
    }

    #[test]
    fn b_moves_to_word_starts_backwards() {
        let b = buf("out line now");
        assert_eq!(word_back(&b, at(9), 1, false), Some(at(4)));
        assert_eq!(
            word_back(&b, at(6), 1, false),
            Some(at(4)),
            "inside a word: its start"
        );
        assert_eq!(word_back(&b, at(11), 3, false), Some(at(0)));
        assert_eq!(word_back(&b, at(0), 1, false), None);
    }

    #[test]
    fn caret_skips_leading_blanks() {
        assert_eq!(first_non_blank(&buf("  word"), 0), at(2));
        assert_eq!(first_non_blank(&buf("   "), 0), at(3));
    }

    #[test]
    fn find_and_till_both_ways() {
        let b = buf("seperate");
        // s e p e r a t e
        assert_eq!(find(&b, at(0), Find::To, 'e', 1), Some(at(1)));
        assert_eq!(find(&b, at(0), Find::To, 'e', 2), Some(at(3)));
        assert_eq!(find(&b, at(0), Find::Till, 'r', 1), Some(at(3)));
        assert_eq!(find(&b, at(7), Find::BackTo, 'p', 1), Some(at(2)));
        assert_eq!(find(&b, at(7), Find::BackTill, 'p', 1), Some(at(3)));
        assert_eq!(find(&b, at(0), Find::To, 'z', 1), None);
        assert_eq!(find(&b, at(0), Find::To, 'e', 4), None, "only three e's");
    }

    #[test]
    fn till_next_to_the_target_stays_put() {
        let b = buf("ab");
        assert_eq!(find(&b, at(0), Find::Till, 'b', 1), Some(at(0)));
    }

    #[test]
    fn running_out_of_words_goes_as_far_as_it_can() {
        let b = buf("ab cd ef");
        assert_eq!(word_back(&b, at(6), 5, false), Some(at(0)));
        assert_eq!(word_end(&b, at(0), 9, false), Some(at(7)));
        assert_eq!(word_end(&b, at(7), 1, false), None, "nothing to move to");
    }

    #[test]
    fn paragraphs() {
        let b = buf("one\ntwo\n\nthree\n\nfour");
        assert_eq!(paragraph_forward(&b, at(1), 1), Pos::new(2, 0));
        assert_eq!(paragraph_forward(&b, at(0), 2), Pos::new(4, 0));
        assert_eq!(
            paragraph_forward(&b, Pos::new(5, 0), 1),
            Pos::new(5, 4),
            "the end"
        );
        assert_eq!(paragraph_back(&b, Pos::new(3, 2), 1), Pos::new(2, 0));
        assert_eq!(paragraph_back(&b, Pos::new(3, 2), 2), Pos::new(0, 0));
    }

    #[test]
    fn inner_and_around_word() {
        let b = buf("a lot more");
        assert_eq!(word_object(&b, at(3), false), (at(2), at(5)));
        assert_eq!(
            word_object(&b, at(3), true),
            (at(2), at(6)),
            "with trailing blank"
        );
        assert_eq!(
            word_object(&b, at(8), true),
            (at(5), at(10)),
            "last word: leading blank"
        );
        assert_eq!(
            word_object(&b, at(1), false),
            (at(1), at(2)),
            "on a blank: the blanks"
        );
    }
}
