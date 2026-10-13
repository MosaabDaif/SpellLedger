//! Key bindings for every mode, as data. The app looks keys up here and `:help` lists
//! this same table, so the help can't drift from what the keys really do.
//!
//! M0 has fixed bindings, and multi-key sequences (`gg`) only in NORMAL, without a timeout.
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
    /// The answer box while typing (INSERT and REPLACE).
    Typing,
    /// The answer box in NORMAL mode.
    Answer,
    /// The `:` command line and the `/` search line.
    Prompt,
    /// The `:help` overlay.
    Help,
    /// Checked before every other context.
    Everywhere,
}

impl Context {
    /// Every context, in the order `:help` lists them.
    pub const ALL: [Context; 5] = [
        Context::Typing,
        Context::Answer,
        Context::Prompt,
        Context::Help,
        Context::Everywhere,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Context::Typing => "Answer box, typing (INSERT)",
            Context::Answer => "Answer box (NORMAL)",
            Context::Prompt => "Command line (:) and search (/)",
            Context::Help => "Help",
            Context::Everywhere => "Everywhere",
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
    Backspace,
    DeleteWord,
    DeleteToStart,
    Submit,
    Run,
    Normal,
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
    Quit,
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
            Action::Backspace => "delete the character before the cursor",
            Action::DeleteWord => "delete the word before the cursor",
            Action::DeleteToStart => "delete everything before the cursor",
            Action::Submit => "check the answer",
            Action::Run => "run the command or search",
            Action::Normal => "back to NORMAL",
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
            Action::Quit => "quit; every answer is already saved",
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
        use KeyCode::{Backspace as Bs, Down as DownKey, End, Enter, Esc, Home, Up as UpKey};
        let (typing, answer, prompt, help, everywhere) = (
            Context::Typing,
            Context::Answer,
            Context::Prompt,
            Context::Help,
            Context::Everywhere,
        );
        let one = |c| vec![Key::plain(c)];
        let code = |c| vec![Key::code(c)];
        let ctrl = |c| vec![Key::ctrl(c)];
        // Ctrl-h is Backspace on terminals that send ^H for it, as in vim.
        let table: Vec<(Context, Vec<Key>, Action)> = vec![
            (typing, code(Enter), Submit),
            (typing, code(Esc), Normal),
            (typing, code(Bs), Backspace),
            (typing, ctrl('h'), Backspace),
            (typing, ctrl('w'), DeleteWord),
            (typing, ctrl('u'), DeleteToStart),
            (typing, code(KeyCode::Left), Left),
            (typing, code(KeyCode::Right), Right),
            (typing, code(Home), LineStart),
            (typing, code(End), LineEnd),
            // No answer contains ':', so it opens the command line even while typing:
            // the first-run hint says ":help", and someone new to vim types just that.
            (typing, one(':'), CommandLine),
            (answer, code(Enter), Submit),
            (answer, one('i'), Insert),
            (answer, one('a'), Append),
            (answer, one('I'), InsertAtStart),
            (answer, one('A'), AppendAtEnd),
            (answer, one('R'), Replace),
            (answer, one('h'), Left),
            (answer, code(KeyCode::Left), Left),
            (answer, one('l'), Right),
            (answer, code(KeyCode::Right), Right),
            (answer, one('0'), LineStart),
            (answer, one('$'), LineEnd),
            (answer, one(':'), CommandLine),
            (answer, one('?'), Help),
            (prompt, code(Enter), Run),
            (prompt, code(Esc), Normal),
            (prompt, code(Bs), Backspace),
            (prompt, ctrl('h'), Backspace),
            (prompt, ctrl('w'), DeleteWord),
            (prompt, ctrl('u'), DeleteToStart),
            (prompt, code(KeyCode::Left), Left),
            (prompt, code(KeyCode::Right), Right),
            (prompt, code(Home), LineStart),
            (prompt, code(End), LineEnd),
            (help, one('j'), Down),
            (help, code(DownKey), Down),
            (help, one('k'), Up),
            (help, code(UpKey), Up),
            (help, ctrl('d'), HalfPageDown),
            (help, ctrl('u'), HalfPageUp),
            (help, vec![Key::plain('g'), Key::plain('g')], Top),
            (help, one('G'), Bottom),
            (help, one('/'), Search),
            (help, one('n'), SearchNext),
            (help, one('N'), SearchPrev),
            (help, one(':'), CommandLine),
            (help, one('q'), Close),
            (help, code(Esc), Normal),
            // Everything is saved as it happens, so Ctrl-c can always quit at once.
            (everywhere, ctrl('c'), Quit),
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
        assert!(rows.contains(&("q".to_string(), "close")));
        assert!(rows.contains(&("Esc".to_string(), "back to NORMAL")));
    }

    #[test]
    fn typing_keys_are_in_the_table() {
        let map = Keymap::default();
        for (key, action) in [
            (Key::code(KeyCode::Enter), Action::Submit),
            (Key::ctrl('h'), Action::Backspace),
            (Key::ctrl('w'), Action::DeleteWord),
            (Key::plain(':'), Action::CommandLine),
        ] {
            assert!(matches!(map.lookup(Context::Typing, &[key]), Lookup::Found(a) if a == action));
        }
        assert!(matches!(
            map.lookup(Context::Typing, &[Key::plain('x')]),
            Lookup::NotFound
        ));
    }
}
