//! App key bindings for every context, as data: the default table plus mappings from
//! `init.lua`. The app looks keys up here first, and `:help` lists this same table,
//! so the help can't drift from what the keys really do.
//!
//! Editing keys (`x`, `dw`, `ciw` …) are not here: they belong to the answer box's
//! editor ([`crate::editor`]), which gets every key this table doesn't claim, as in
//! vim, where mappings come first and built-in commands get the rest.

use crossterm::event::KeyCode;

pub use crate::key::{Key, display_sequence};
use crate::key::{Token, parse_keys};

/// Where a binding applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The answer box while typing (INSERT and REPLACE).
    Typing,
    /// The answer box in NORMAL mode.
    Answer,
    /// The writing editor (`:draft`, `:e`, `spell check`) while typing.
    WritingTyping,
    /// The writing editor in NORMAL: the check keys.
    Writing,
    /// The learning list (`:learning`) in NORMAL.
    Learning,
    /// The `:` command line and the `/` search line.
    Prompt,
    /// Practice screens without a box: Study before covering, the result, the summary.
    Card,
    /// The `:words` list.
    List,
    /// One word, opened from the list.
    Word,
    /// The progress view (`:today`).
    Progress,
    /// A `:test` card while typing.
    TestTyping,
    /// A `:test` card in NORMAL.
    Test,
    /// The test report.
    Report,
    /// The plan (`:plan`): today's blocks, or the rule card.
    Plan,
    /// `:listen` while typing what I hear.
    ListenTyping,
    /// `:listen` in NORMAL, and its result.
    Listen,
    /// The `:help` overlay.
    Help,
    /// Checked before every other context.
    Everywhere,
}

impl Context {
    /// Every context, in the order `:help` lists them.
    pub const ALL: [Context; 18] = [
        Context::Typing,
        Context::Answer,
        Context::WritingTyping,
        Context::Writing,
        Context::Learning,
        Context::Card,
        Context::List,
        Context::Word,
        Context::Progress,
        Context::TestTyping,
        Context::Test,
        Context::Report,
        Context::Plan,
        Context::ListenTyping,
        Context::Listen,
        Context::Prompt,
        Context::Help,
        Context::Everywhere,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Context::Typing => "Answer box, typing (INSERT)",
            Context::Answer => "Answer box (NORMAL)",
            Context::Card => "Study, result and summary screens (NORMAL, no box)",
            Context::List => "The :words list",
            Context::Word => "A word, opened from the list",
            Context::Progress => "Progress (:today)",
            Context::TestTyping => "A :test card, typing (INSERT)",
            Context::Test => "A :test card (NORMAL)",
            Context::Report => "The test report (:test report)",
            Context::Plan => "The 14-day plan (:plan)",
            Context::ListenTyping => ":listen, typing (INSERT)",
            Context::Listen => ":listen (NORMAL), and its result",
            Context::WritingTyping => "Writing editor, typing (INSERT)",
            Context::Writing => "Writing editor (NORMAL): :draft, :e, spell check",
            Context::Learning => "The learning list (NORMAL): :learning, spell learn",
            Context::Prompt => "Command line (:) and search (/)",
            Context::Help => "Help",
            Context::Everywhere => "Everywhere",
        }
    }
}

/// Everything a key can be bound to. The names (see [`Action::name`]) are what
/// `s.keymap.set(mode, lhs, action)` takes in `init.lua`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Submit,
    Normal,
    CommandLine,
    Help,
    Hint,
    Define,
    SayWord,
    SaySentence,
    Next,
    RateAgain,
    RateHard,
    RateGood,
    RateEasy,
    Mnemonic,
    Suspend,
    Undo,
    Open,
    Add,
    Syllables,
    HideSentence,
    NextFlag,
    PrevFlag,
    Suggest,
    GoodWord,
    WrongWord,
    SwitchSpan,
    NextPanel,
    PrevPanel,
    Drill,
    /// `:plan`: start the block under the cursor.
    StartBlock,
    /// `:listen`: say the sentence again, slower or faster.
    Replay,
    Slower,
    Faster,
    Run,
    Left,
    Right,
    LineStart,
    LineEnd,
    Backspace,
    DeleteWord,
    DeleteToStart,
    Complete,
    CompleteBack,
    HistoryBack,
    HistoryForward,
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
    /// Every action, for looking names up.
    const ALL: [Action; 56] = [
        Action::Submit,
        Action::Normal,
        Action::CommandLine,
        Action::Help,
        Action::Hint,
        Action::Define,
        Action::SayWord,
        Action::SaySentence,
        Action::Next,
        Action::RateAgain,
        Action::RateHard,
        Action::RateGood,
        Action::RateEasy,
        Action::Mnemonic,
        Action::Suspend,
        Action::Undo,
        Action::Open,
        Action::Add,
        Action::Syllables,
        Action::HideSentence,
        Action::NextFlag,
        Action::PrevFlag,
        Action::Suggest,
        Action::GoodWord,
        Action::WrongWord,
        Action::SwitchSpan,
        Action::NextPanel,
        Action::PrevPanel,
        Action::Drill,
        Action::StartBlock,
        Action::Replay,
        Action::Slower,
        Action::Faster,
        Action::Run,
        Action::Left,
        Action::Right,
        Action::LineStart,
        Action::LineEnd,
        Action::Backspace,
        Action::DeleteWord,
        Action::DeleteToStart,
        Action::Complete,
        Action::CompleteBack,
        Action::HistoryBack,
        Action::HistoryForward,
        Action::Down,
        Action::Up,
        Action::HalfPageDown,
        Action::HalfPageUp,
        Action::Top,
        Action::Bottom,
        Action::Search,
        Action::SearchNext,
        Action::SearchPrev,
        Action::Close,
        Action::Quit,
    ];

    /// The name a mapping in `init.lua` uses.
    pub fn name(self) -> &'static str {
        match self {
            Action::Submit => "submit",
            Action::Normal => "normal",
            Action::CommandLine => "command_line",
            Action::Help => "help",
            Action::Hint => "hint",
            Action::Define => "define",
            Action::SayWord => "say_word",
            Action::SaySentence => "say_sentence",
            Action::Next => "next",
            Action::RateAgain => "rate_again",
            Action::RateHard => "rate_hard",
            Action::RateGood => "rate_good",
            Action::RateEasy => "rate_easy",
            Action::Mnemonic => "mnemonic",
            Action::Suspend => "suspend",
            Action::Undo => "undo",
            Action::Open => "open",
            Action::Add => "add",
            Action::Syllables => "syllables",
            Action::HideSentence => "hide_sentence",
            Action::NextFlag => "next_flag",
            Action::PrevFlag => "prev_flag",
            Action::Suggest => "suggest",
            Action::GoodWord => "good_word",
            Action::WrongWord => "wrong_word",
            Action::SwitchSpan => "switch_span",
            Action::NextPanel => "next_panel",
            Action::PrevPanel => "prev_panel",
            Action::Drill => "drill",
            Action::StartBlock => "start_block",
            Action::Replay => "replay",
            Action::Slower => "slower",
            Action::Faster => "faster",
            Action::Run => "run",
            Action::Left => "left",
            Action::Right => "right",
            Action::LineStart => "line_start",
            Action::LineEnd => "line_end",
            Action::Backspace => "backspace",
            Action::DeleteWord => "delete_word",
            Action::DeleteToStart => "delete_to_start",
            Action::Complete => "complete",
            Action::CompleteBack => "complete_back",
            Action::HistoryBack => "history_back",
            Action::HistoryForward => "history_forward",
            Action::Down => "down",
            Action::Up => "up",
            Action::HalfPageDown => "half_page_down",
            Action::HalfPageUp => "half_page_up",
            Action::Top => "top",
            Action::Bottom => "bottom",
            Action::Search => "search",
            Action::SearchNext => "search_next",
            Action::SearchPrev => "search_prev",
            Action::Close => "close",
            Action::Quit => "quit",
        }
    }

    /// Looks up an action by name. `<Esc>` names the "back to NORMAL" action, as in
    /// `s.keymap.set("i", "jk", "<Esc>")`.
    pub fn from_name(name: &str) -> Option<Action> {
        if name.eq_ignore_ascii_case("<esc>") {
            return Some(Action::Normal);
        }
        Action::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn describe(self) -> &'static str {
        match self {
            Action::Submit => "check the answer, or go on",
            Action::Normal => "back to NORMAL",
            Action::CommandLine => "command line",
            Action::Help => "this help",
            Action::Hint => "hint: the next letter (makes the rating Hard)",
            Action::Define => "the definition (the word hidden until I answer)",
            Action::SayWord => "say the word aloud (from M7)",
            Action::SaySentence => "say the sentence aloud (from M7)",
            Action::Next => "the next card",
            Action::RateAgain => "rate it Again instead, and go on",
            Action::RateHard => "rate it Hard instead, and go on",
            Action::RateGood => "rate it Good instead, and go on",
            Action::RateEasy => "rate it Easy instead, and go on",
            Action::Mnemonic => "write or edit my mnemonic for the word",
            Action::Suspend => "suspend the word (or bring it back)",
            Action::Undo => "undo the last dd",
            Action::Open => "open the word",
            Action::Add => "capture a word (opens :add)",
            Action::Syllables => "write my own split into syllables (a captured word)",
            Action::HideSentence => "never show this sentence again; show the next one",
            Action::NextFlag => "the next flagged word",
            Action::PrevFlag => "the previous flagged word",
            Action::Suggest => "suggestions for the word; a number puts it in and logs my miss",
            Action::GoodWord => "the word is fine: into my dictionary (a trap: this text only)",
            Action::WrongWord => {
                "log the word under the cursor as my mistake: I type the right form"
            }
            Action::SwitchSpan => "today, this week, 30 days, all time",
            Action::NextPanel => "the next panel: words, slips, repeat offenders",
            Action::PrevPanel => "the panel before",
            Action::Drill => "on a slip: drill it now; on a repeat offender: open the word",
            Action::Replay => "say the sentence again",
            Action::Slower => "speak slower (this session)",
            Action::Faster => "speak faster (this session)",
            Action::StartBlock => {
                "start the block under the cursor (the pattern shows its rule card first)"
            }
            Action::Run => "run the command or search",
            Action::Left => "cursor left",
            Action::Right => "cursor right",
            Action::LineStart => "cursor to the start",
            Action::LineEnd => "cursor to the end",
            Action::Backspace => "delete before the cursor; on an empty line, leave it",
            Action::DeleteWord => "delete the word before the cursor",
            Action::DeleteToStart => "delete everything before the cursor",
            Action::Complete => "complete a command, option, topic or path",
            Action::CompleteBack => "previous completion",
            Action::HistoryBack => "older command (matching what's typed)",
            Action::HistoryForward => "newer command",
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
    pub keys: Vec<Token>,
    pub action: Action,
    /// From `init.lua` rather than the defaults.
    pub user: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Lookup {
    Found(Action),
    /// The keys so far start a longer binding: wait for more, up to `timeoutlen`.
    /// `exact` is what to run if the wait times out (`g` when both `g` and `gg` exist).
    Pending {
        exact: Option<Action>,
    },
    NotFound,
}

pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Default for Keymap {
    fn default() -> Self {
        use Action::*;
        use KeyCode::{BackTab, Backspace as Bs, Down as DownKey, End, Enter, Esc, Home, Tab};
        let (writing_typing, writing) = (Context::WritingTyping, Context::Writing);
        let learning = Context::Learning;
        let (test_typing, test) = (Context::TestTyping, Context::Test);
        let (report, plan) = (Context::Report, Context::Plan);
        let (listen_typing, listen) = (Context::ListenTyping, Context::Listen);
        let (typing, answer, card, list, word, progress, prompt, help, everywhere) = (
            Context::Typing,
            Context::Answer,
            Context::Card,
            Context::List,
            Context::Word,
            Context::Progress,
            Context::Prompt,
            Context::Help,
            Context::Everywhere,
        );
        let k = |key: Key| vec![Token::Key(key)];
        let one = |c| k(Key::plain(c));
        let code = |c| k(Key::code(c));
        let ctrl = |c| k(Key::ctrl(c));
        let leader = |c| vec![Token::Leader, Token::Key(Key::plain(c))];
        let table: Vec<(Context, Vec<Token>, Action)> = vec![
            (typing, code(Enter), Submit),
            (typing, code(Esc), Normal),
            // No answer contains ':', so it opens the command line even while typing:
            // the first-run hint says ":help", and someone new to vim types just that.
            (typing, one(':'), CommandLine),
            (answer, code(Enter), Submit),
            (answer, one(':'), CommandLine),
            (answer, one('?'), Help),
            (answer, one('K'), Define),
            (
                answer,
                vec![Token::Key(Key::plain('g')), Token::Key(Key::plain('x'))],
                HideSentence,
            ),
            (answer, leader('h'), Hint),
            (answer, leader('l'), SayWord),
            (answer, leader('s'), SaySentence),
            (card, code(Enter), Submit),
            (card, one('n'), Next),
            (card, one('1'), RateAgain),
            (card, one('2'), RateHard),
            (card, one('3'), RateGood),
            (card, one('4'), RateEasy),
            (
                card,
                vec![Token::Key(Key::plain('g')), Token::Key(Key::plain('m'))],
                Mnemonic,
            ),
            (
                card,
                vec![Token::Key(Key::plain('g')), Token::Key(Key::plain('x'))],
                HideSentence,
            ),
            (card, vec![Token::Key(Key::plain('d')); 2], Suspend),
            (card, one('u'), Undo),
            (card, one('K'), Define),
            (card, one(':'), CommandLine),
            (card, one('?'), Help),
            (card, leader('l'), SayWord),
            (card, leader('s'), SaySentence),
            (list, one('j'), Down),
            (list, code(DownKey), Down),
            (list, one('k'), Up),
            (list, code(KeyCode::Up), Up),
            (list, ctrl('d'), HalfPageDown),
            (list, ctrl('u'), HalfPageUp),
            (list, vec![Token::Key(Key::plain('g')); 2], Top),
            (list, one('G'), Bottom),
            (list, one('/'), Search),
            (list, one('n'), SearchNext),
            (list, one('N'), SearchPrev),
            (list, code(Enter), Open),
            (list, one('K'), Define),
            (list, one('o'), Add),
            (list, vec![Token::Key(Key::plain('d')); 2], Suspend),
            (list, one('u'), Undo),
            (list, one(':'), CommandLine),
            (list, one('?'), Help),
            (list, one('q'), Close),
            (list, code(Esc), Close),
            (
                word,
                vec![Token::Key(Key::plain('g')), Token::Key(Key::plain('m'))],
                Mnemonic,
            ),
            (
                word,
                vec![Token::Key(Key::plain('g')), Token::Key(Key::plain('s'))],
                Syllables,
            ),
            (word, vec![Token::Key(Key::plain('d')); 2], Suspend),
            (word, one('u'), Undo),
            (word, one(':'), CommandLine),
            (word, one('?'), Help),
            (word, one('q'), Close),
            (progress, code(Tab), SwitchSpan),
            (progress, one('j'), Down),
            (progress, code(DownKey), Down),
            (progress, one('k'), Up),
            (progress, code(KeyCode::Up), Up),
            (progress, one('l'), NextPanel),
            (progress, code(KeyCode::Right), NextPanel),
            (progress, one('h'), PrevPanel),
            (progress, code(KeyCode::Left), PrevPanel),
            (progress, code(Enter), Drill),
            (progress, one(':'), CommandLine),
            (progress, one('?'), Help),
            (progress, one('q'), Close),
            (progress, code(Esc), Close),
            // The test: Enter answers, and nothing else helps (no hints, no K).
            (test_typing, code(Enter), Submit),
            (test_typing, code(Esc), Normal),
            (test, code(Enter), Submit),
            (test, one(':'), CommandLine),
            (test, one('?'), Help),
            (report, one('j'), Down),
            (report, code(DownKey), Down),
            (report, one('k'), Up),
            (report, code(KeyCode::Up), Up),
            (report, ctrl('d'), HalfPageDown),
            (report, ctrl('u'), HalfPageUp),
            (report, vec![Token::Key(Key::plain('g')); 2], Top),
            (report, one('G'), Bottom),
            (report, one(':'), CommandLine),
            (report, one('?'), Help),
            (report, one('q'), Close),
            (report, code(Esc), Close),
            (plan, one('j'), Down),
            (plan, code(DownKey), Down),
            (plan, one('k'), Up),
            (plan, code(KeyCode::Up), Up),
            (plan, code(Enter), StartBlock),
            (plan, one(':'), CommandLine),
            (plan, one('?'), Help),
            (plan, one('q'), Close),
            (plan, code(Esc), Close),
            // :listen: Space replays (no <leader> keys here, so it never waits).
            (listen_typing, code(Enter), Submit),
            (listen_typing, code(Esc), Normal),
            (listen, code(Enter), Submit),
            (listen, one(' '), Replay),
            (listen, one('-'), Slower),
            (listen, one('+'), Faster),
            (
                listen,
                vec![Token::Key(Key::plain(']')), Token::Key(Key::plain('s'))],
                NextFlag,
            ),
            (
                listen,
                vec![Token::Key(Key::plain('[')), Token::Key(Key::plain('s'))],
                PrevFlag,
            ),
            (
                listen,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('w'))],
                WrongWord,
            ),
            (listen, one(':'), CommandLine),
            (listen, one('?'), Help),
            (word, code(Esc), Close),
            (writing_typing, code(Esc), Normal),
            (
                writing,
                vec![Token::Key(Key::plain(']')), Token::Key(Key::plain('s'))],
                NextFlag,
            ),
            (
                writing,
                vec![Token::Key(Key::plain('[')), Token::Key(Key::plain('s'))],
                PrevFlag,
            ),
            (
                writing,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('='))],
                Suggest,
            ),
            (
                writing,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('g'))],
                GoodWord,
            ),
            (
                writing,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('w'))],
                WrongWord,
            ),
            (writing, one(':'), CommandLine),
            (writing, one('?'), Help),
            (
                learning,
                vec![Token::Key(Key::plain(']')), Token::Key(Key::plain('s'))],
                NextFlag,
            ),
            (
                learning,
                vec![Token::Key(Key::plain('[')), Token::Key(Key::plain('s'))],
                PrevFlag,
            ),
            (
                learning,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('='))],
                Suggest,
            ),
            (
                learning,
                vec![Token::Key(Key::plain('z')), Token::Key(Key::plain('g'))],
                GoodWord,
            ),
            (learning, code(Esc), Normal),
            (learning, one(':'), CommandLine),
            (learning, one('?'), Help),
            (prompt, code(Enter), Run),
            (prompt, code(Esc), Normal),
            (prompt, code(Bs), Backspace),
            // Ctrl-h is Backspace on terminals that send ^H for it, as in vim.
            (prompt, ctrl('h'), Backspace),
            (prompt, ctrl('w'), DeleteWord),
            (prompt, ctrl('u'), DeleteToStart),
            (prompt, code(KeyCode::Left), Left),
            (prompt, code(KeyCode::Right), Right),
            (prompt, code(Home), LineStart),
            (prompt, code(End), LineEnd),
            (prompt, code(Tab), Complete),
            (prompt, code(BackTab), CompleteBack),
            (prompt, code(KeyCode::Up), HistoryBack),
            (prompt, code(DownKey), HistoryForward),
            (help, one('j'), Down),
            (help, code(DownKey), Down),
            (help, one('k'), Up),
            (help, code(KeyCode::Up), Up),
            (help, ctrl('d'), HalfPageDown),
            (help, ctrl('u'), HalfPageUp),
            (help, vec![Token::Key(Key::plain('g')); 2], Top),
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
                    user: false,
                })
                .collect(),
        }
    }
}

impl Keymap {
    /// The defaults plus mappings from `init.lua`. Returns a problem for each mapping
    /// that can't be used (it's skipped, as an invalid option is).
    pub fn with_mappings(mappings: &[crate::config::Mapping]) -> (Keymap, Vec<String>) {
        let mut map = Keymap::default();
        let mut problems = Vec::new();
        for m in mappings {
            if let Err(problem) = map.add(&m.mode, &m.lhs, &m.rhs) {
                problems.push(format!("keymap.set({:?}, {:?}): {problem}", m.mode, m.lhs));
            }
        }
        (map, problems)
    }

    /// Adds one mapping: `mode` is "n" or "i", `lhs` vim key notation, `rhs` an
    /// action name. A mapping wins over a default binding of the same keys.
    pub fn add(&mut self, mode: &str, lhs: &str, rhs: &str) -> Result<(), String> {
        let keys = parse_keys(lhs).map_err(|e| e.to_string())?;
        let action = Action::from_name(rhs)
            .ok_or_else(|| format!("unknown action: {rhs} (see :help keys)"))?;
        let candidates: &[Context] = match mode {
            "i" => &[
                Context::Typing,
                Context::WritingTyping,
                Context::TestTyping,
                Context::ListenTyping,
            ],
            "n" => &[
                Context::Answer,
                Context::Writing,
                Context::Learning,
                Context::Card,
                Context::List,
                Context::Word,
                Context::Progress,
                Context::Test,
                Context::Report,
                Context::Plan,
                Context::Listen,
                Context::Help,
            ],
            other => return Err(format!("mode must be \"n\" or \"i\", not {other:?}")),
        };
        // A mapping applies wherever its action makes sense in that mode.
        let contexts: Vec<Context> = candidates
            .iter()
            .copied()
            .filter(|&c| self.offers(c, action))
            .collect();
        if contexts.is_empty() {
            return Err(format!("{rhs} can't be used in mode {mode:?}"));
        }
        for context in contexts {
            // User mappings go first, so they win over defaults.
            self.bindings.insert(
                0,
                Binding {
                    context,
                    keys: keys.clone(),
                    action,
                    user: true,
                },
            );
        }
        Ok(())
    }

    /// Whether `action` belongs in `context`: some default binding there uses it.
    fn offers(&self, context: Context, action: Action) -> bool {
        self.bindings
            .iter()
            .any(|b| !b.user && b.context == context && b.action == action)
    }

    /// Looks up the keys typed so far in `context`, with `<leader>` standing for
    /// `leader`.
    pub fn lookup(&self, context: Context, keys: &[Key], leader: char) -> Lookup {
        let mut exact = None;
        let mut longer = false;
        for b in self.bindings.iter().filter(|b| b.context == context) {
            let resolved: Vec<Key> = b.keys.iter().map(|t| t.resolve(leader)).collect();
            if resolved == keys {
                exact.get_or_insert(b.action);
            } else if resolved.len() > keys.len() && resolved.starts_with(keys) {
                longer = true;
            }
        }
        match (exact, longer) {
            (Some(action), false) => Lookup::Found(action),
            (exact, true) => Lookup::Pending { exact },
            (None, false) => Lookup::NotFound,
        }
    }

    /// Bindings for `:help`: one row per action in table order, keys joined with " ".
    pub fn help_rows(&self, context: Context) -> Vec<(String, &'static str)> {
        let mut rows: Vec<(Action, Vec<String>)> = Vec::new();
        for b in self.bindings.iter().filter(|b| b.context == context) {
            let keys: String = b.keys.iter().map(|t| t.display()).collect();
            match rows.iter_mut().find(|(a, _)| *a == b.action) {
                Some((_, all)) if !all.contains(&keys) => all.push(keys),
                Some(_) => {}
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
    use crate::config::Mapping;

    const SPACE: char = ' ';

    fn keys(notation: &str) -> Vec<Key> {
        parse_keys(notation)
            .unwrap()
            .into_iter()
            .map(|t| t.resolve(SPACE))
            .collect()
    }

    #[test]
    fn single_keys_are_found_per_context() {
        let map = Keymap::default();
        assert_eq!(
            map.lookup(Context::Answer, &keys("?"), SPACE),
            Lookup::Found(Action::Help)
        );
        assert_eq!(
            map.lookup(Context::Help, &keys("?"), SPACE),
            Lookup::NotFound
        );
        assert_eq!(
            map.lookup(Context::Answer, &keys("x"), SPACE),
            Lookup::NotFound,
            "editing keys belong to the editor"
        );
    }

    #[test]
    fn gg_waits_for_the_second_g() {
        let map = Keymap::default();
        assert_eq!(
            map.lookup(Context::Help, &keys("g"), SPACE),
            Lookup::Pending { exact: None }
        );
        assert_eq!(
            map.lookup(Context::Help, &keys("gg"), SPACE),
            Lookup::Found(Action::Top)
        );
        assert_eq!(
            map.lookup(Context::Help, &keys("gx"), SPACE),
            Lookup::NotFound
        );
    }

    #[test]
    fn leader_follows_the_option() {
        let map = Keymap::default();
        assert_eq!(
            map.lookup(Context::Answer, &keys("<Space>h"), SPACE),
            Lookup::Found(Action::Hint)
        );
        assert_eq!(
            map.lookup(Context::Answer, &keys(",h"), ','),
            Lookup::Found(Action::Hint)
        );
        assert_eq!(
            map.lookup(Context::Answer, &keys("<Space>h"), ','),
            Lookup::NotFound
        );
    }

    #[test]
    fn the_spec_mappings_load() {
        let (map, problems) = Keymap::with_mappings(&[
            Mapping {
                mode: "i".into(),
                lhs: "jk".into(),
                rhs: "<Esc>".into(),
            },
            Mapping {
                mode: "n".into(),
                lhs: "<leader>h".into(),
                rhs: "hint".into(),
            },
        ]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            map.lookup(Context::Typing, &keys("j"), SPACE),
            Lookup::Pending { exact: None }
        );
        assert_eq!(
            map.lookup(Context::Typing, &keys("jk"), SPACE),
            Lookup::Found(Action::Normal)
        );
    }

    #[test]
    fn a_mapping_wins_and_can_shadow_a_prefix() {
        let mut map = Keymap::default();
        map.add("n", "g", "bottom").unwrap();
        assert_eq!(
            map.lookup(Context::Help, &keys("g"), SPACE),
            Lookup::Pending {
                exact: Some(Action::Bottom)
            },
            "g alone runs after the timeout; gg is still there"
        );
        map.add("n", "?", "command_line").unwrap();
        assert_eq!(
            map.lookup(Context::Answer, &keys("?"), SPACE),
            Lookup::Found(Action::CommandLine)
        );
    }

    #[test]
    fn bad_mappings_are_reported() {
        let mut map = Keymap::default();
        assert_eq!(
            map.add("n", "x", "fly").unwrap_err(),
            "unknown action: fly (see :help keys)"
        );
        assert_eq!(
            map.add("v", "x", "help").unwrap_err(),
            "mode must be \"n\" or \"i\", not \"v\""
        );
        assert_eq!(
            map.add("i", "jj", "hint").unwrap_err(),
            "hint can't be used in mode \"i\""
        );
        assert!(
            map.add("n", "<Esc", "help")
                .unwrap_err()
                .contains("no closing >")
        );
    }

    #[test]
    fn every_action_name_round_trips() {
        for action in Action::ALL {
            assert_eq!(Action::from_name(action.name()), Some(action));
        }
        assert_eq!(Action::from_name("<ESC>"), Some(Action::Normal));
    }

    #[test]
    fn help_rows_merge_keys_for_the_same_action() {
        let map = Keymap::default();
        let rows = map.help_rows(Context::Help);
        assert_eq!(rows[0], ("j ↓".to_string(), "scroll down"));
        assert!(rows.contains(&("gg".to_string(), "go to the top")));
        assert!(rows.contains(&("q".to_string(), "close")));
        let answer = map.help_rows(Context::Answer);
        assert!(answer.contains(&(
            "<leader>h".to_string(),
            "hint: the next letter (makes the rating Hard)"
        )));
    }
}
