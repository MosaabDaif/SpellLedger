//! Keys: one key press, and vim's notation for writing keys in mappings
//! (`<leader>h`, `<C-d>`, `<Esc>`, `jk`).

use std::fmt;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A key press with the modifiers we care about. Shift is folded into the character
/// (`G`, not Shift-g), and Ctrl-[ is Esc, as in vim. Alt never gets here: the app
/// splits Alt-x back into Esc and x.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
}

impl Key {
    pub const fn plain(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            ctrl: false,
        }
    }

    pub const fn ctrl(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            ctrl: true,
        }
    }

    pub const fn code(code: KeyCode) -> Key {
        Key { code, ctrl: false }
    }

    pub const ESC: Key = Key::code(KeyCode::Esc);

    pub fn from_event(event: KeyEvent) -> Key {
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        match event.code {
            // Most terminals send Ctrl-[ as a plain Esc already; some report it as a char.
            KeyCode::Char('[') if ctrl => Key::ESC,
            code => Key { code, ctrl },
        }
    }

    /// The character typed, if this is a plain character key.
    pub fn char(self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if !self.ctrl => Some(c),
            _ => None,
        }
    }

    /// How the key is written in `:help` and in the pending-keys area.
    pub fn display(self) -> String {
        let name = match self.code {
            KeyCode::Char(' ') => "Space".to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Esc => "Esc".into(),
            KeyCode::Enter => "Enter".into(),
            KeyCode::Backspace => "Backspace".into(),
            KeyCode::Tab => "Tab".into(),
            KeyCode::BackTab => "Shift-Tab".into(),
            KeyCode::Delete => "Del".into(),
            KeyCode::Up => "↑".into(),
            KeyCode::Down => "↓".into(),
            KeyCode::Left => "←".into(),
            KeyCode::Right => "→".into(),
            other => format!("{other:?}"),
        };
        if self.ctrl {
            format!("Ctrl-{name}")
        } else {
            name
        }
    }
}

/// Writes a key sequence the way vim's showcmd does: `gg`, `2d`, `Ctrl-d`.
pub fn display_sequence(keys: &[Key]) -> String {
    keys.iter().map(|k| k.display()).collect()
}

/// One element of a key sequence as written in a mapping: a key, or `<leader>`,
/// which is looked up when the keys are matched so `:set leader` takes effect at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Key(Key),
    Leader,
}

impl Token {
    /// The key this stands for, given the current leader.
    pub fn resolve(self, leader: char) -> Key {
        match self {
            Token::Key(key) => key,
            Token::Leader => Key::plain(leader),
        }
    }

    pub fn display(self) -> String {
        match self {
            Token::Key(key) => key.display(),
            Token::Leader => "<leader>".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotationError(pub String);

impl fmt::Display for NotationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Parses vim key notation: plain characters, and names in angle brackets
/// (`<Esc>`, `<CR>`, `<C-d>`, `<leader>`, `<lt>` for a literal `<`). Names ignore case.
pub fn parse_keys(notation: &str) -> Result<Vec<Token>, NotationError> {
    let mut tokens = Vec::new();
    let mut rest = notation;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let close = rest
                .find('>')
                .ok_or_else(|| NotationError(format!("no closing > in {notation:?}")))?;
            tokens.push(parse_name(&rest[1..close], notation)?);
            rest = &rest[close + 1..];
        } else {
            tokens.push(Token::Key(Key::plain(c)));
            rest = &rest[c.len_utf8()..];
        }
    }
    if tokens.is_empty() {
        return Err(NotationError("an empty key sequence".into()));
    }
    Ok(tokens)
}

fn parse_name(name: &str, notation: &str) -> Result<Token, NotationError> {
    let lower = name.to_ascii_lowercase();
    let code = |code| Ok(Token::Key(Key::code(code)));
    match lower.as_str() {
        "leader" => Ok(Token::Leader),
        "esc" => code(KeyCode::Esc),
        "cr" | "enter" | "return" => code(KeyCode::Enter),
        "bs" | "backspace" => code(KeyCode::Backspace),
        "tab" => code(KeyCode::Tab),
        "s-tab" => code(KeyCode::BackTab),
        "space" => Ok(Token::Key(Key::plain(' '))),
        "lt" => Ok(Token::Key(Key::plain('<'))),
        "bar" => Ok(Token::Key(Key::plain('|'))),
        "bslash" => Ok(Token::Key(Key::plain('\\'))),
        "up" => code(KeyCode::Up),
        "down" => code(KeyCode::Down),
        "left" => code(KeyCode::Left),
        "right" => code(KeyCode::Right),
        "home" => code(KeyCode::Home),
        "end" => code(KeyCode::End),
        "del" | "delete" => code(KeyCode::Delete),
        _ => {
            if let Some(key) = lower.strip_prefix("c-") {
                let mut chars = key.chars();
                return match (chars.next(), chars.next()) {
                    (Some('['), None) => Ok(Token::Key(Key::ESC)),
                    (Some(c), None) => Ok(Token::Key(Key::ctrl(c))),
                    _ => Err(NotationError(format!("<{name}>: Ctrl takes one character"))),
                };
            }
            if lower.starts_with("m-") || lower.starts_with("a-") {
                return Err(NotationError(format!(
                    "<{name}>: Alt can't be mapped (terminals send Alt-x as Esc then x)"
                )));
            }
            Err(NotationError(format!(
                "unknown key <{name}> in {notation:?}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(notation: &str) -> Vec<Token> {
        parse_keys(notation).unwrap()
    }

    #[test]
    fn plain_characters() {
        assert_eq!(
            keys("jk"),
            [Token::Key(Key::plain('j')), Token::Key(Key::plain('k'))]
        );
    }

    #[test]
    fn named_keys_ignore_case() {
        assert_eq!(keys("<Esc>"), [Token::Key(Key::ESC)]);
        assert_eq!(keys("<esc>"), [Token::Key(Key::ESC)]);
        assert_eq!(keys("<CR>"), [Token::Key(Key::code(KeyCode::Enter))]);
        assert_eq!(keys("<Space>"), [Token::Key(Key::plain(' '))]);
        assert_eq!(keys("<lt>"), [Token::Key(Key::plain('<'))]);
    }

    #[test]
    fn control_keys() {
        assert_eq!(keys("<C-d>"), [Token::Key(Key::ctrl('d'))]);
        assert_eq!(
            keys("<c-D>"),
            [Token::Key(Key::ctrl('d'))],
            "folded to lower case"
        );
        assert_eq!(keys("<C-[>"), [Token::Key(Key::ESC)], "Ctrl-[ is Esc");
    }

    #[test]
    fn leader_is_kept_symbolic() {
        let parsed = keys("<leader>h");
        assert_eq!(parsed, [Token::Leader, Token::Key(Key::plain('h'))]);
        assert_eq!(parsed[0].resolve(' '), Key::plain(' '));
        assert_eq!(parsed[0].resolve(','), Key::plain(','));
    }

    #[test]
    fn mixed_sequences() {
        assert_eq!(
            keys("g<C-g>x"),
            [
                Token::Key(Key::plain('g')),
                Token::Key(Key::ctrl('g')),
                Token::Key(Key::plain('x')),
            ]
        );
    }

    #[test]
    fn errors_say_what_is_wrong() {
        let err = |s| parse_keys(s).unwrap_err().to_string();
        assert_eq!(err("<Esc"), "no closing > in \"<Esc\"");
        assert_eq!(err("<Escape>"), "unknown key <Escape> in \"<Escape>\"");
        assert!(err("<M-x>").contains("Alt can't be mapped"));
        assert_eq!(err(""), "an empty key sequence");
    }

    #[test]
    fn shift_is_folded_and_ctrl_bracket_is_esc() {
        let shifted = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(Key::from_event(shifted), Key::plain('G'));
        let ctrl_bracket = KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL);
        assert_eq!(Key::from_event(ctrl_bracket), Key::ESC);
    }
}
