//! NORMAL-mode key bindings, as data. The app looks keys up here and `:help` lists
//! this same table, so the help can't drift from what the keys really do.
//!
//! M0 has fixed bindings and multi-key sequences without a timeout (`gg`).
//! M1 adds `<leader>`, `timeoutlen`, counts and mappings from `init.lua`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A key press with the modifiers we care about. Shift is folded into the character
/// (`G`, not Shift-g), and Ctrl-[ is Esc, as in vim.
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

    pub fn from_event(event: KeyEvent) -> Key {
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        match event.code {
            // Most terminals send Ctrl-[ as a plain Esc already; some report it as a char.
            KeyCode::Char('[') if ctrl => Key::code(KeyCode::Esc),
            code => Key { code, ctrl },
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

/// Writes a key sequence the way vim's showcmd does: `gg`, `Ctrl-d`.
pub fn display_sequence(keys: &[Key]) -> String {
    keys.iter().map(|k| k.display()).collect()
}

/// Where a binding applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The answer box, in NORMAL mode.
    Answer,
    /// The `:help` overlay.
    Help,
}

impl Context {
    pub fn title(self) -> &'static str {
        match self {
            Context::Answer => "Answer box (NORMAL)",
            Context::Help => "Help",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Insert,
    Append,
    InsertAtStart,
    AppendAtEnd,
    Replace,
    Left,
    Right,
    LineStart,
    LineEnd,
    CommandLine,
    Help,
    Down,
    Up,
    HalfPageDown,
    HalfPageUp,
    Top,
    Bottom,
    Search,
    SearchNext,
    SearchPrev,
    Close,
}

impl Action {
    pub fn describe(self) -> &'static str {
        match self {
            Action::Insert => "type before the cursor (INSERT)",
            Action::Append => "type after the cursor",
            Action::InsertAtStart => "type at the start",
            Action::AppendAtEnd => "type at the end",
            Action::Replace => "type over letters (REPLACE)",
            Action::Left => "cursor left",
            Action::Right => "cursor right",
            Action::LineStart => "cursor to the start",
            Action::LineEnd => "cursor to the end",
            Action::CommandLine => "command line",
            Action::Help => "this help",
            Action::Down => "scroll down",
            Action::Up => "scroll up",
            Action::HalfPageDown => "half a page down",
            Action::HalfPageUp => "half a page up",
            Action::Top => "go to the top",
            Action::Bottom => "go to the bottom",
            Action::Search => "search",
            Action::SearchNext => "next match",
            Action::SearchPrev => "previous match",
            Action::Close => "close",
        }
    }
}

pub struct Binding {
    pub context: Context,
    pub keys: Vec<Key>,
    pub action: Action,
}

pub enum Lookup {
    Found(Action),
    /// The keys so far start a longer binding: wait for more.
    Pending,
    NotFound,
}

pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Default for Keymap {
    fn default() -> Self {
        use Action::*;
        let (answer, help) = (Context::Answer, Context::Help);
        let one = |c| vec![Key::plain(c)];
        let table: Vec<(Context, Vec<Key>, Action)> = vec![
            (answer, one('i'), Insert),
            (answer, one('a'), Append),
            (answer, one('I'), InsertAtStart),
            (answer, one('A'), AppendAtEnd),
            (answer, one('R'), Replace),
            (answer, one('h'), Left),
            (answer, vec![Key::code(KeyCode::Left)], Left),
            (answer, one('l'), Right),
            (answer, vec![Key::code(KeyCode::Right)], Right),
            (answer, one('0'), LineStart),
            (answer, one('$'), LineEnd),
            (answer, one(':'), CommandLine),
            (answer, one('?'), Help),
            (help, one('j'), Down),
            (help, vec![Key::code(KeyCode::Down)], Down),
            (help, one('k'), Up),
            (help, vec![Key::code(KeyCode::Up)], Up),
            (help, vec![Key::ctrl('d')], HalfPageDown),
            (help, vec![Key::ctrl('u')], HalfPageUp),
            (help, vec![Key::plain('g'), Key::plain('g')], Top),
            (help, one('G'), Bottom),
            (help, one('/'), Search),
            (help, one('n'), SearchNext),
            (help, one('N'), SearchPrev),
            (help, one(':'), CommandLine),
            (help, one('q'), Close),
            (help, vec![Key::code(KeyCode::Esc)], Close),
        ];
        Keymap {
            bindings: table
                .into_iter()
                .map(|(context, keys, action)| Binding {
                    context,
                    keys,
                    action,
                })
                .collect(),
        }
    }
}

impl Keymap {
    pub fn lookup(&self, context: Context, keys: &[Key]) -> Lookup {
        let mut pending = false;
        for b in self.bindings.iter().filter(|b| b.context == context) {
            if b.keys == keys {
                return Lookup::Found(b.action);
            }
            if b.keys.len() > keys.len() && b.keys.starts_with(keys) {
                pending = true;
            }
        }
        if pending {
            Lookup::Pending
        } else {
            Lookup::NotFound
        }
    }

    /// Bindings for `:help`: one row per action in table order, keys joined with " ".
    pub fn help_rows(&self, context: Context) -> Vec<(String, &'static str)> {
        let mut rows: Vec<(Action, Vec<String>)> = Vec::new();
        for b in self.bindings.iter().filter(|b| b.context == context) {
            let keys = display_sequence(&b.keys);
            match rows.iter_mut().find(|(a, _)| *a == b.action) {
                Some((_, all)) => all.push(keys),
                None => rows.push((b.action, vec![keys])),
            }
        }
        rows.into_iter()
            .map(|(action, keys)| (keys.join(" "), action.describe()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_keys_are_found_per_context() {
        let map = Keymap::default();
        assert!(matches!(
            map.lookup(Context::Answer, &[Key::plain('i')]),
            Lookup::Found(Action::Insert)
        ));
        assert!(matches!(
            map.lookup(Context::Help, &[Key::plain('i')]),
            Lookup::NotFound
        ));
    }

    #[test]
    fn gg_waits_for_the_second_g() {
        let map = Keymap::default();
        let g = Key::plain('g');
        assert!(matches!(map.lookup(Context::Help, &[g]), Lookup::Pending));
        assert!(matches!(
            map.lookup(Context::Help, &[g, g]),
            Lookup::Found(Action::Top)
        ));
        assert!(matches!(
            map.lookup(Context::Help, &[g, Key::plain('x')]),
            Lookup::NotFound
        ));
    }

    #[test]
    fn shift_is_folded_and_ctrl_bracket_is_esc() {
        let shifted = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(Key::from_event(shifted), Key::plain('G'));
        let ctrl_bracket = KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL);
        assert_eq!(Key::from_event(ctrl_bracket), Key::code(KeyCode::Esc));
        let ctrl_d = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
        assert_eq!(Key::from_event(ctrl_d), Key::ctrl('d'));
    }

    #[test]
    fn help_rows_merge_keys_for_the_same_action() {
        let map = Keymap::default();
        let rows = map.help_rows(Context::Help);
        assert_eq!(rows[0], ("j ↓".to_string(), "scroll down"));
        assert!(rows.contains(&("gg".to_string(), "go to the top")));
        assert!(rows.contains(&("q Esc".to_string(), "close")));
    }
}
