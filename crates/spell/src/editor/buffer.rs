//! The text being edited: lines of characters.
//!
//! Answer boxes have one line, but the buffer is lines from the start so the same
//! code can grow into the writing editor. Columns count characters, not bytes.

/// A place in the buffer. `col` may equal the line's length: just past its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buffer {
    /// Never empty: an empty buffer is one empty line.
    lines: Vec<Vec<char>>,
}

impl Default for Buffer {
    fn default() -> Self {
        Buffer {
            lines: vec![Vec::new()],
        }
    }
}

impl Buffer {
    // Only tests build a buffer from text until the writing editor opens files (M4).
    #[cfg(test)]
    pub fn from_text(text: &str) -> Buffer {
        Buffer {
            lines: text.split('\n').map(|l| l.chars().collect()).collect(),
        }
    }

    pub fn text(&self) -> String {
        let lines: Vec<String> = self.lines.iter().map(|l| l.iter().collect()).collect();
        lines.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, line: usize) -> &[char] {
        &self.lines[line]
    }

    pub fn line_len(&self, line: usize) -> usize {
        self.lines[line].len()
    }

    /// The character at `pos`, or `None` past the end of its line.
    pub fn char_at(&self, pos: Pos) -> Option<char> {
        self.lines.get(pos.line)?.get(pos.col).copied()
    }

    pub fn insert(&mut self, pos: Pos, c: char) {
        self.lines[pos.line].insert(pos.col, c);
    }

    pub fn set_char(&mut self, pos: Pos, c: char) {
        self.lines[pos.line][pos.col] = c;
    }

    /// Deletes from `start` up to (not including) `end`, joining lines if the range
    /// crosses them. Returns the deleted text.
    pub fn delete(&mut self, start: Pos, end: Pos) -> String {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let end = Pos::new(end.line, end.col.min(self.line_len(end.line)));
        if start.line == end.line {
            return self.lines[start.line].drain(start.col..end.col).collect();
        }
        let tail: Vec<char> = self.lines[end.line].split_off(end.col);
        let mut removed: String = self.lines[start.line].drain(start.col..).collect();
        for line in self.lines.drain(start.line + 1..=end.line) {
            removed.push('\n');
            removed.extend(line);
        }
        self.lines[start.line].extend(tail);
        removed
    }

    /// Moves `pos` back inside the buffer: a valid line, and at most the line's length.
    pub fn clamp(&self, pos: Pos) -> Pos {
        let line = pos.line.min(self.lines.len() - 1);
        Pos::new(line, pos.col.min(self.lines[line].len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_through_lines() {
        for text in ["", "outline", "two\nlines", "\n"] {
            assert_eq!(Buffer::from_text(text).text(), text);
        }
        assert!(Buffer::from_text("").is_empty());
    }

    #[test]
    fn delete_within_a_line() {
        let mut b = Buffer::from_text("out line");
        assert_eq!(b.delete(Pos::new(0, 3), Pos::new(0, 4)), " ");
        assert_eq!(b.text(), "outline");
    }

    #[test]
    fn delete_across_lines_joins_them() {
        let mut b = Buffer::from_text("one\ntwo\nthree");
        assert_eq!(b.delete(Pos::new(0, 2), Pos::new(2, 1)), "e\ntwo\nt");
        assert_eq!(b.text(), "onhree");
    }

    #[test]
    fn delete_accepts_a_reversed_range() {
        let mut b = Buffer::from_text("abcdef");
        b.delete(Pos::new(0, 4), Pos::new(0, 1));
        assert_eq!(b.text(), "aef");
    }
}
