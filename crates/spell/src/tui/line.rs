//! A one-line text buffer with a cursor, used by the `:` and `/` prompts and by the
//! M0 stand-in for the answer box. M1 replaces the answer box with the edtui `Editor`.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineBuffer {
    chars: Vec<char>,
    /// Index into `chars`. May equal `chars.len()` (after the last character).
    cursor: usize,
}

impl LineBuffer {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The text before the cursor, for working out where to draw it.
    pub fn before_cursor(&self) -> String {
        self.chars[..self.cursor].iter().collect()
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    pub fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    /// REPLACE mode: type over the character under the cursor, or append at the end.
    pub fn overwrite(&mut self, c: char) {
        if self.cursor < self.chars.len() {
            self.chars[self.cursor] = c;
            self.cursor += 1;
        } else {
            self.insert(c);
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    /// Ctrl-w: delete the word before the cursor, and any spaces after it.
    pub fn delete_word_before(&mut self) {
        let mut start = self.cursor;
        while start > 0 && self.chars[start - 1].is_whitespace() {
            start -= 1;
        }
        while start > 0 && !self.chars[start - 1].is_whitespace() {
            start -= 1;
        }
        self.chars.drain(start..self.cursor);
        self.cursor = start;
    }

    /// Ctrl-u: delete everything before the cursor.
    pub fn delete_to_start(&mut self) {
        self.chars.drain(..self.cursor);
        self.cursor = 0;
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    /// In NORMAL mode the cursor sits on a character, never after the last one.
    pub fn clamp_to_last_char(&mut self) {
        self.cursor = self.cursor.min(self.chars.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> LineBuffer {
        let mut b = LineBuffer::default();
        text.chars().for_each(|c| b.insert(c));
        b
    }

    #[test]
    fn insert_and_backspace_at_the_cursor() {
        let mut b = buffer("outne");
        b.left();
        b.left();
        b.insert('l');
        b.insert('i');
        assert_eq!(b.text(), "outline");
        b.end();
        b.backspace();
        assert_eq!(b.text(), "outlin");
    }

    #[test]
    fn ctrl_w_deletes_the_previous_word_and_trailing_spaces() {
        let mut b = buffer("set theme  ");
        b.delete_word_before();
        assert_eq!(b.text(), "set ");
        b.delete_word_before();
        assert_eq!(b.text(), "");
    }

    #[test]
    fn ctrl_u_deletes_to_the_start() {
        let mut b = buffer("help about");
        b.left();
        b.left();
        b.delete_to_start();
        assert_eq!(b.text(), "ut");
        assert_eq!(b.before_cursor(), "");
    }

    #[test]
    fn overwrite_replaces_then_appends() {
        let mut b = buffer("cat");
        b.home();
        b.overwrite('b');
        b.overwrite('o');
        b.overwrite('o');
        b.overwrite('k');
        assert_eq!(b.text(), "book");
    }

    #[test]
    fn normal_mode_cursor_stays_on_a_character() {
        let mut b = buffer("abc");
        b.clamp_to_last_char();
        assert_eq!(b.before_cursor(), "ab");
        let mut empty = LineBuffer::default();
        empty.clamp_to_last_char();
        assert_eq!(empty.before_cursor(), "");
    }
}
