//! The app: state, key handling and drawing.
//!
//! Nothing here touches the real terminal, so tests drive it by feeding key events
//! (with made-up times, for `timeoutlen`) and rendering into ratatui's `TestBackend`.
//!
//! Keys go through three layers, as in vim:
//! 1. the app keymap ([`Keymap`]): bindings and `init.lua` mappings, which may wait
//!    `timeoutlen` for the rest of a sequence (`<leader>h`, `jk`);
//! 2. the prompt or the help page, when one is open;
//! 3. the active [`Editor`] (the writing editor when it's open, else the answer box),
//!    which gets every key the keymap doesn't claim.
//!
//! Practice screens without a box (Study before covering, the result, the summary)
//! take NORMAL keys from the `Card` context instead of the editor. The practice flow
//! itself is in `app/flow.rs`.

use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use spell_core::day::Calendar;
use spell_core::db::Ledger;
use spell_core::options::Options;
use spell_core::paths::Paths;
use spell_core::practice::Selection;
use spell_core::status::{StatusCounts, status_counts};

use super::commands::{self, Command};
use super::help::{HelpDoc, HelpView, SearchResult};
use super::keys::{self, Action, Context, Key, Keymap, Lookup};
use super::learning::Learning;
use super::listen::ListenView;
use super::mode::{CursorShape, Mode};
use super::plan::PlanView;
use super::practice::{Practice, Screen};
use super::progress::ProgressView;
use super::prompt::{History, Prompt, PromptKind};
use super::statusline::{self, Status};
use super::test::{ReportView, TestView};
use super::theme::Theme;
use super::words::WordsList;
use super::writing::Writing;
use crate::config::{self, Config};
use crate::editor::{EditMode, Editor};
use spell_core::lex::Lexicon;
use spell_core::progress::Progress;
use spell_core::words::Details;
use writing_view::{Choice, Correcting};

/// The smallest screen the layout is designed for.
pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 16;
/// The main column never gets wider than this, so lines stay easy to read.
const COLUMN_WIDTH: u16 = 72;

pub const FIRST_RUN_HINT: &str =
    "Type the word and press Enter · Esc for vim keys · :help for everything";
/// The same hint for screens narrower than it.
const FIRST_RUN_HINT_SHORT: &str = "Type the word, Enter · Esc: vim keys · :help";
/// The `meta` key recording that the first-run hint has been shown.
const WELCOMED: &str = "welcomed";

/// What the command line shows when I'm not typing in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Info(String),
    /// Shown as `E: ...`, so it reads as an error without colour.
    Error(String),
}

pub struct App {
    ledger: Ledger,
    paths: Paths,
    /// The live options: init.lua's, then any `:set` changes.
    options: Options,
    /// What init.lua loaded, kept for `:help config` (problems and mappings).
    config: Config,
    tz: TimeZone,
    no_color: bool,
    theme: Theme,
    keymap: Keymap,
    /// The answer box. Its mode (NORMAL, INSERT, REPLACE) is the app's mode unless a
    /// prompt or the help page is on top.
    editor: Editor,
    /// Open while `:help` is showing; it covers the main pane.
    help: Option<HelpView>,
    /// The `:` or `/` line while I'm typing in it.
    prompt: Option<Prompt>,
    history: History,
    /// Where command history is saved. `None` in tests, which mustn't write anywhere.
    history_file: Option<std::path::PathBuf>,
    message: Option<Message>,
    /// Keys that may be the start of a mapping (`<leader>`, the `j` of `jk`),
    /// waiting for the rest or for `timeoutlen`. Shown in the statusline.
    pending: Vec<Key>,
    /// When the last pending key came in.
    pending_since: Option<Instant>,
    /// While typing: how many characters of `pending` are already in the box. A
    /// mapping such as `jk` types its `j` at once, and takes it back if `k` follows.
    pending_typed: usize,
    last_search: Option<String>,
    counts: StatusCounts,
    practice: Practice,
    /// The dictionary data, when there is any: definitions and checks for `:add`,
    /// Oxford spelling for grading.
    lexicon: Option<Lexicon>,
    /// The `:words` list, while it's open (over practice).
    words: Option<WordsList>,
    /// A word opened from the list (over the list).
    word: Option<Details>,
    /// `:today`: the progress view and what it shows (over everything but help).
    progress: Option<(ProgressView, Progress)>,
    /// A `:test` card on screen (over practice).
    test: Option<TestView>,
    /// The test report (over everything but help and a word).
    report: Option<ReportView>,
    /// `:plan`: today's blocks (over practice).
    plan_view: Option<PlanView>,
    /// `:listen`, while it's open (over practice).
    listen: Option<ListenView>,
    /// Text-to-speech, in the background (see `crate::speech`).
    speaker: crate::speech::Speaker,
    /// The speaking speed, in percent: `-` and `+` in `:listen` change it.
    speed: u32,
    /// Said once: that there's no speech, and that audio plays where spell runs.
    told_no_speech: bool,
    told_ssh: bool,
    /// The `tts` and `piper_voice` options the speaker was chosen with.
    speech_for: (Vec<String>, String),
    /// The plan running, if one is, and today's day of it.
    plan: Option<(spell_core::plan::Plan, u32)>,
    /// For the plan's minutes: the last key, the block on screen then, and the
    /// seconds not yet written (see `app/plan_view.rs`).
    last_key: Option<Instant>,
    time_block: Option<spell_core::plan::Block>,
    time_secs: f64,
    /// `:add color`: waiting for y or n to save the British spelling instead.
    confirm: Option<PendingAdd>,
    /// `K`'s entry, drawn over the card. Any key closes it.
    popup: Option<Vec<Line<'static>>>,
    /// A numbered list waiting for a number (`z=`, `:try`): any other key closes it.
    choice: Option<Choice>,
    /// The writing editor (`:draft`, `:e`, `spell check`), over practice.
    writing: Option<Writing>,
    /// The learning list (`:learning`), over practice.
    learning: Option<Learning>,
    /// `zw`: the word being logged, waiting for its right form on the command line.
    correcting: Option<Correcting>,
    /// Started by `spell try`: the app quits once the try is done.
    try_quits: bool,
    /// What `spell try` prints when the app has closed.
    farewell: Option<String>,
    /// The resume place as last written (see `app/resume.rs`), what was on screen
    /// then, and when a change made since is due to be saved.
    place_written: String,
    place_moment: String,
    place_due: Option<Instant>,
    quit: bool,
}

/// Everything the app starts from.
pub struct Setup {
    pub ledger: Ledger,
    pub lexicon: Option<Lexicon>,
    /// What went wrong at start (the dictionary data, today's backup): shown at once.
    pub lex_problem: Option<String>,
    pub paths: Paths,
    pub config: Config,
    pub tz: TimeZone,
    pub no_color: bool,
    pub start: Start,
    /// Text-to-speech: the machine's (`Speaker::new`), or silence in tests.
    pub speaker: crate::speech::Speaker,
}

/// What to practise first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// Plain `spell`: back where I left off (see `app/resume.rs`).
    Resume,
    /// `spell --fresh`, `spell practice`: a new session of the daily queue.
    Daily,
    Pack(String),
    /// Today's captures (`spell practice --new`).
    Captures,
    /// A word `spell learn` just saved, and what saving it said.
    Learn(i64, String),
    /// `spell check <file>` (or `-`: no path): the text, checked.
    Check {
        path: Option<std::path::PathBuf>,
        text: String,
    },
    /// `spell try <word>`.
    Try(String),
    /// `spell learn` with no word: the learning list, with lines from stdin added.
    Learning(String),
}

/// An `:add` waiting for its y/n.
pub struct PendingAdd {
    pub typed: String,
    pub british: String,
    pub sentence: Option<String>,
    pub source: Option<String>,
    /// `:learn`: drill it as soon as it's saved.
    pub learn: bool,
}

impl App {
    pub fn new(setup: Setup) -> App {
        let Setup {
            ledger,
            lexicon,
            lex_problem,
            paths,
            config,
            tz,
            no_color,
            start,
            speaker,
        } = setup;
        let history = History::load(&paths.history_file);
        let history_file = Some(paths.history_file.clone());
        let speech_for = (
            config.options.tts.clone(),
            config.options.piper_voice.clone(),
        );
        let mut app = App {
            ledger,
            paths,
            theme: Theme::new(config.options.theme, no_color),
            options: config.options.clone(),
            config,
            tz,
            no_color,
            keymap: Keymap::default(),
            // Answer boxes open in INSERT so I can type at once.
            editor: Editor::single_line(is_answer_char),
            help: None,
            prompt: None,
            history,
            history_file,
            message: None,
            pending: Vec::new(),
            pending_since: None,
            pending_typed: 0,
            last_search: None,
            counts: StatusCounts::default(),
            practice: Practice::new(Selection::Daily),
            lexicon,
            words: None,
            word: None,
            progress: None,
            test: None,
            report: None,
            plan_view: None,
            plan: None,
            listen: None,
            speaker,
            speed: spell_core::tts::SPEED,
            told_no_speech: false,
            told_ssh: false,
            speech_for,
            last_key: None,
            time_block: None,
            time_secs: 0.0,
            confirm: None,
            popup: None,
            choice: None,
            writing: None,
            learning: None,
            correcting: None,
            try_quits: false,
            farewell: None,
            place_written: String::new(),
            place_moment: String::new(),
            place_due: None,
            quit: false,
        };
        app.load_mappings();
        app.refresh_plan();
        // `spell` opens straight into practice: where I left off, or on the first card.
        let mut resumed = resume::Resumed::default();
        let (practice, views) = match app.saved_place(&mut resumed) {
            Some(place) => (place.practice, Some(place.views)),
            None => (None, None),
        };
        let chooses_practice = matches!(
            start,
            Start::Daily | Start::Pack(_) | Start::Captures | Start::Learn(..)
        );
        if matches!(start, Start::Pack(_) | Start::Captures | Start::Learn(..)) {
            // The draft or list I left comes back first, so practice closes it as
            // usual: a draft saved and measured, the list kept.
            if let Some(views) = views {
                app.resume_views(views, &mut resume::Resumed::default());
            }
        } else {
            if chooses_practice || !app.resume_practice(practice, &mut resumed) {
                app.start_practice(Selection::Daily);
            }
            if let Some(views) = views {
                app.resume_views(views, &mut resumed);
            }
        }
        match start {
            Start::Resume | Start::Daily => {
                if let Some(line) = resumed.message() {
                    app.info(&line);
                }
            }
            Start::Pack(slug) => app.practice_command(&slug),
            Start::Captures => app.practice_command("new"),
            Start::Learn(word_id, report) => {
                app.start_practice(Selection::Words(vec![word_id]));
                app.info(&report);
            }
            Start::Check { path, text } => {
                // A draft I left is saved and measured first.
                app.close_writing(false);
                app.open_text(path, &text, true);
            }
            Start::Learning(more) => app.open_learning(&more),
            Start::Try(word) => {
                app.try_quits = true;
                app.try_command(&word);
                // Nothing to show (no dictionary data): say why in the shell, and go.
                if app.choice.is_none() {
                    app.farewell = app.message.as_ref().map(|m| match m {
                        Message::Info(text) => text.clone(),
                        Message::Error(text) => format!("E: {text}"),
                    });
                    app.quit = true;
                }
            }
        }
        if app.practice.session_id.is_none() {
            // `--new` with nothing captured today, or an unknown pack: the daily queue,
            // with the message saying why.
            let message = app.message.take();
            app.start_practice(Selection::Daily);
            app.message = message.or(app.message.take());
        }
        app.refresh_counts();
        // Config problems first, then the dictionary data's, then a ledger error from
        // refresh_counts, then the hint.
        app.message = config_message(&app.config)
            .or(lex_problem.map(Message::Error))
            .or(app.message.take());
        if app.message.is_none() {
            app.welcome();
        }
        app.save_place();
        app
    }

    /// Shows the first-run hint, once per ledger. Recorded in the ledger itself, so it
    /// doesn't matter which command happened to create the file.
    fn welcome(&mut self) {
        match self.ledger.meta(WELCOMED) {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.message = Some(Message::Info(FIRST_RUN_HINT.into()));
                if let Err(e) = self.ledger.set_meta(WELCOMED, "1") {
                    self.error(format!("could not write the ledger: {e}"));
                }
            }
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }

    /// Builds the keymap from the defaults and init.lua's mappings. Mappings that
    /// can't be used join the config's problems.
    fn load_mappings(&mut self) {
        let (keymap, problems) = Keymap::with_mappings(&self.config.mappings);
        self.keymap = keymap;
        self.config.problems.extend(problems);
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// A line for the shell once the app has closed (`spell try`).
    pub fn farewell(&self) -> Option<&str> {
        self.farewell.as_deref()
    }

    /// How often to redraw with no keys coming in: every second while a draft's
    /// timer is showing.
    pub fn redraw_every(&self) -> Option<Duration> {
        self.writing
            .as_ref()
            .filter(|w| matches!(&w.source, super::writing::Source::Draft { targets, .. } if targets.secs.is_some()))
            .map(|_| Duration::from_secs(1))
    }

    /// The mode the statusline shows.
    pub fn mode(&self) -> Mode {
        match (&self.prompt, &self.help) {
            (Some(p), _) if p.kind == PromptKind::Search => Mode::Search,
            (Some(_), _) => Mode::Command,
            (None, Some(_)) => Mode::Normal,
            (None, None) if self.overlay().is_some() || !self.has_editor() => Mode::Normal,
            (None, None) => match self.ed().mode() {
                EditMode::Normal => Mode::Normal,
                EditMode::Insert => Mode::Insert,
                EditMode::Replace => Mode::Replace,
                EditMode::Visual => Mode::Visual,
                EditMode::VisualLine => Mode::VisualLine,
            },
        }
    }

    /// The cursor shape for the current mode, or `None` when no cursor is shown.
    pub fn cursor_shape(&self) -> Option<CursorShape> {
        match self.mode() {
            Mode::Normal if self.overlay().is_some() || !self.has_editor() => None,
            // `r` waiting for its letter looks like REPLACE, as in vim.
            Mode::Normal if self.ed().awaiting_replacement() => Some(CursorShape::Underline),
            mode => Some(mode.cursor_shape()),
        }
    }

    /// When the pending keys time out, if any are waiting.
    pub fn deadline(&self) -> Option<Instant> {
        self.pending_since.map(|since| since + self.timeout())
    }

    fn timeout(&self) -> Duration {
        Duration::from_millis(u64::from(self.options.timeoutlen))
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                self.handle_key_at(key, Instant::now())
            }
            // Answers are typed, never pasted, so a paste only reaches the command line
            // (its first line: Enter would run it) and the writing editor, while typing.
            Event::Paste(text) => {
                if self.prompt.is_none()
                    && self.overlay().is_none()
                    && (self.writing.is_some() || self.learning.is_some())
                {
                    self.ed_mut().paste(&text);
                } else if let Some(prompt) = &mut self.prompt {
                    text.lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| !c.is_control())
                        .for_each(|c| prompt.line.insert(c));
                    prompt.edited();
                }
                self.note_change(Instant::now());
            }
            // A resize needs nothing: the next draw uses the new size.
            _ => {}
        }
    }

    #[cfg(test)]
    pub fn handle_key(&mut self, event: KeyEvent) {
        self.handle_key_at(event, Instant::now());
    }

    pub fn handle_key_at(&mut self, event: KeyEvent, now: Instant) {
        self.track_time(now);
        self.dispatch_key(event, now);
        self.note_change(now);
    }

    fn dispatch_key(&mut self, mut event: KeyEvent, now: Instant) {
        // A terminal sends Alt-x as ESC then x, so a fast Esc followed by `:` (or two
        // keys that arrive in one read over SSH or through tmux) reaches us as Alt-:.
        // Nothing is bound to Alt, so split it back into Esc and the key.
        if event.modifiers.contains(KeyModifiers::ALT) {
            self.handle_key_at(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), now);
            event.modifiers.remove(KeyModifiers::ALT);
        }
        let key = Key::from_event(event);
        let leader = self.options.leader;
        if let Lookup::Found(action) = self.keymap.lookup(Context::Everywhere, &[key], leader) {
            return self.run(action);
        }
        // K's entry closes on any key, which does nothing else.
        if self.popup.take().is_some() {
            return;
        }
        // A numbered list: a number picks, anything else closes it.
        if let Some(choice) = self.choice.take() {
            return self.pick(choice, key);
        }
        // `:add color` asked y/n: this key is the answer.
        if let Some(pending) = self.confirm.take() {
            return self.confirm_add(pending, key);
        }
        if self.prompt.is_some() {
            self.prompt_key(key);
        } else if let Some(context) = self.overlay() {
            self.normal_key(key, context, now);
        } else if !self.has_editor() {
            self.normal_key(key, self.card_context(), now);
        } else if !self.ed().mode().is_typing() {
            self.normal_key(key, self.editor_contexts().0, now);
        } else {
            self.typing_key(key, now);
        }
    }

    /// Called when no key came in before [`App::deadline`]: the pending keys are
    /// taken as they are.
    pub fn tick(&mut self, now: Instant) {
        self.save_if_due(now);
        if self.deadline().is_none_or(|d| now < d) {
            return;
        }
        self.pending_since = None;
        if self.prompt.is_none()
            && self.overlay().is_none()
            && self.has_editor()
            && self.ed().mode().is_typing()
        {
            // Typing: the keys are already in the box.
            self.pending.clear();
            self.pending_typed = 0;
            return;
        }
        let context = self.normal_context();
        match self
            .keymap
            .lookup(context, &self.pending, self.options.leader)
        {
            Lookup::Found(action)
            | Lookup::Pending {
                exact: Some(action),
            } => {
                self.pending.clear();
                self.run(action);
            }
            _ => self.flush_to_editor(context),
        }
    }

    /// What's on top of practice, if anything: help over a word over the list.
    fn overlay(&self) -> Option<Context> {
        // A word opened from the progress view (a repeat offender) sits above it.
        if self.help.is_some() {
            Some(Context::Help)
        } else if self.word.is_some() {
            Some(Context::Word)
        } else if self.report.is_some() {
            Some(Context::Report)
        } else if self.plan_view.is_some() {
            Some(Context::Plan)
        } else if self.progress.is_some() {
            Some(Context::Progress)
        } else if self.words.is_some() {
            Some(Context::List)
        } else {
            None
        }
    }

    fn normal_context(&self) -> Context {
        if let Some(context) = self.overlay() {
            context
        } else if !self.has_editor() {
            self.card_context()
        } else {
            self.editor_contexts().0
        }
    }

    /// NORMAL on the answer box or the help page: mappings first, then the editor.
    fn normal_key(&mut self, key: Key, context: Context, now: Instant) {
        // Halfway through an editor command (`d`, `f`, `r`), every key is the
        // editor's: `f<Space>` finds a space, it doesn't start a <leader> mapping.
        if matches!(
            context,
            Context::Answer | Context::Writing | Context::Test | Context::Listen
        ) && self.pending.is_empty()
            && !self.ed().pending_keys().is_empty()
        {
            // Except Enter in the answer box: it always submits, so it drops the
            // half-typed command.
            if context == Context::Writing || key != Key::code(KeyCode::Enter) {
                self.ed_mut().handle(key);
                return;
            }
            self.ed_mut().cancel_pending();
        }
        self.pending.push(key);
        match self
            .keymap
            .lookup(context, &self.pending, self.options.leader)
        {
            Lookup::Found(action) => {
                self.pending.clear();
                self.pending_since = None;
                self.ed_mut().cancel_pending();
                self.run(action);
            }
            Lookup::Pending { .. } => self.pending_since = Some(now),
            Lookup::NotFound if self.pending.len() > 1 => {
                // This key broke a longer mapping (`<Space>` then `:`): the keys before
                // it go on their way, and it's looked up again on its own.
                let last = self.pending.pop().expect("more than one key");
                self.flush_to_editor(context);
                self.normal_key(last, context, now);
            }
            Lookup::NotFound => self.flush_to_editor(context),
        }
    }

    /// The pending keys weren't a mapping: in the answer box they're editor keys
    /// (a lone `<Space>` after the timeout moves right, as in vim); on the help page
    /// they mean nothing.
    fn flush_to_editor(&mut self, context: Context) {
        self.pending_since = None;
        let keys = std::mem::take(&mut self.pending);
        if matches!(
            context,
            Context::Answer | Context::Writing | Context::Test | Context::Listen
        ) {
            for key in keys {
                self.ed_mut().handle(key);
            }
        }
    }

    /// INSERT and REPLACE in the answer box.
    fn typing_key(&mut self, key: Key, now: Instant) {
        self.pending.push(key);
        match self
            .keymap
            .lookup(self.editor_contexts().1, &self.pending, self.options.leader)
        {
            Lookup::Found(action) => {
                // Take back what the mapping's first keys typed (the `j` of `jk`).
                for _ in 0..self.pending_typed {
                    self.ed_mut().handle(Key::code(KeyCode::Backspace));
                }
                self.pending.clear();
                self.pending_typed = 0;
                self.pending_since = None;
                self.run(action);
            }
            Lookup::Pending { .. } => {
                // Type it now, so typing never lags; undo it if the mapping completes.
                // Counted by how far the cursor moved, which is right in REPLACE too.
                let before = self.ed().cursor().col;
                self.ed_mut().handle(key);
                self.pending_typed += self.ed().cursor().col.saturating_sub(before);
                self.pending_since = Some(now);
            }
            Lookup::NotFound => {
                let restart = self.pending.len() > 1;
                self.pending.clear();
                self.pending_typed = 0;
                self.pending_since = None;
                if restart {
                    // The earlier keys stay typed; this one may start a mapping itself.
                    self.typing_key(key, now);
                } else {
                    self.ed_mut().handle(key);
                }
            }
        }
    }

    /// The `:` and `/` lines: bound keys act, anything else is typed.
    fn prompt_key(&mut self, key: Key) {
        if let Lookup::Found(action) =
            self.keymap
                .lookup(Context::Prompt, &[key], self.options.leader)
        {
            return self.run(action);
        }
        if let (Some(prompt), Some(c)) = (&mut self.prompt, key.char()) {
            prompt.line.insert(c);
            prompt.edited();
        }
    }

    /// Does what a key is bound to.
    fn run(&mut self, action: Action) {
        match action {
            Action::Submit if self.test.is_some() && self.writing.is_none() => self.submit_test(),
            Action::Submit if self.listen.is_some() && self.writing.is_none() => {
                self.submit_listen()
            }
            Action::Submit => self.go_on(),
            // `n` never covers a Study word: letters typed at it would land in the box.
            Action::Next if matches!(self.practice.screen, Screen::Look(_)) => {}
            Action::Next => self.go_on(),
            // Esc (and Ctrl-[) always end in NORMAL, wherever they're pressed.
            Action::Normal => {
                self.prompt = None;
                self.correcting = None;
                self.help = None;
                self.ed_mut().escape();
                // Leaving INSERT (or Esc in NORMAL) checks the learning list.
                if self.learning.is_some() && self.overlay().is_none() {
                    self.recheck();
                }
            }
            Action::CommandLine => self.open_prompt(PromptKind::Command),
            Action::Search => self.open_prompt(PromptKind::Search),
            Action::Help => self.open_help(None),
            // q on the help page goes back to what was under it as it was (still typing,
            // if I was typing).
            Action::Close => self.close_view(),
            Action::Open => self.open_word(),
            Action::Add => {
                self.open_prompt(PromptKind::Command);
                self.edit_prompt(|line| line.set("add ", usize::MAX));
            }
            Action::Run => {
                let Some(prompt) = self.prompt.take() else {
                    return;
                };
                let text = prompt.line.text();
                match prompt.kind {
                    PromptKind::Command => self.execute(&text),
                    PromptKind::Search => self.search(text.clone()),
                    PromptKind::Mnemonic => return self.save_mnemonic(&text),
                    PromptKind::Syllables => return self.save_syllables(&text),
                    PromptKind::Correction => return self.log_correction(&text),
                }
                // After running it, so a failed save isn't hidden by the command's message.
                self.remember(prompt.kind, &text);
            }
            Action::Backspace => {
                // Backspace on an empty prompt leaves it, as in vim.
                if self.prompt.as_ref().is_some_and(|p| p.line.is_empty()) {
                    self.prompt = None;
                } else {
                    self.edit_prompt(|line| line.backspace());
                }
            }
            Action::Left => self.edit_prompt(|line| line.left()),
            Action::Right => self.edit_prompt(|line| line.right()),
            Action::LineStart => self.edit_prompt(|line| line.home()),
            Action::LineEnd => self.edit_prompt(|line| line.end()),
            Action::DeleteWord => self.edit_prompt(|line| line.delete_word_before()),
            Action::DeleteToStart => self.edit_prompt(|line| line.delete_to_start()),
            Action::Complete | Action::CompleteBack => {
                if let Some(prompt) = &mut self.prompt {
                    prompt.complete(action == Action::Complete);
                }
            }
            Action::HistoryBack | Action::HistoryForward => {
                if let Some(prompt) = &mut self.prompt {
                    prompt.history(&self.history, action == Action::HistoryBack);
                }
            }
            Action::Down if self.overlay() == Some(Context::Plan) => self.move_in_plan(1),
            Action::Up if self.overlay() == Some(Context::Plan) => self.move_in_plan(-1),
            Action::Down if self.overlay() == Some(Context::Report) => self.scroll_report(|_| 1),
            Action::Up if self.overlay() == Some(Context::Report) => self.scroll_report(|_| -1),
            Action::HalfPageDown if self.overlay() == Some(Context::Report) => {
                self.scroll_report(|r| (r.height / 2).max(1) as isize)
            }
            Action::HalfPageUp if self.overlay() == Some(Context::Report) => {
                self.scroll_report(|r| -((r.height / 2).max(1) as isize))
            }
            Action::Top if self.overlay() == Some(Context::Report) => {
                self.scroll_report(|r| -(r.scroll as isize))
            }
            Action::Bottom if self.overlay() == Some(Context::Report) => {
                self.scroll_report(|_| isize::MAX / 2)
            }
            Action::Down if self.overlay() == Some(Context::Progress) => self.scroll_progress(1),
            Action::Up if self.overlay() == Some(Context::Progress) => self.scroll_progress(-1),
            Action::Down => self.navigate(|h| h.scroll_by(1), |l| l.move_by(1)),
            Action::Up => self.navigate(|h| h.scroll_by(-1), |l| l.move_by(-1)),
            Action::HalfPageDown => {
                self.navigate(|h| h.scroll_by(h.half_page()), |l| l.move_by(l.half_page()))
            }
            Action::HalfPageUp => self.navigate(
                |h| h.scroll_by(-h.half_page()),
                |l| l.move_by(-l.half_page()),
            ),
            Action::Top => self.navigate(HelpView::scroll_to_top, WordsList::select_first),
            Action::Bottom => self.navigate(HelpView::scroll_to_bottom, WordsList::select_last),
            Action::SearchNext => self.search_again(true),
            Action::SearchPrev => self.search_again(false),
            Action::Hint => self.hint(),
            Action::Define if self.overlay().is_some() => self.define_word(),
            Action::Define => self.define(),
            Action::SayWord => self.say_word(),
            Action::SaySentence => self.say_sentence(),
            Action::Replay => self.replay(),
            Action::Slower => self.change_speed(false),
            Action::Faster => self.change_speed(true),
            Action::RateAgain => self.rate(1),
            Action::RateHard => self.rate(2),
            Action::RateGood => self.rate(3),
            Action::RateEasy => self.rate(4),
            Action::Mnemonic => self.edit_mnemonic(),
            Action::Syllables => self.edit_syllables(),
            Action::HideSentence => self.hide_sentence(),
            Action::NextFlag if self.listen.is_some() => self.move_in_listen(true),
            Action::PrevFlag if self.listen.is_some() => self.move_in_listen(false),
            Action::WrongWord if self.listen.is_some() => self.log_listen_slip(),
            Action::NextFlag if self.learning.is_some() => self.jump_to_problem(true),
            Action::PrevFlag if self.learning.is_some() => self.jump_to_problem(false),
            Action::Suggest if self.learning.is_some() => self.suggest_on_list(),
            Action::GoodWord if self.learning.is_some() => self.pass_on_list(),
            Action::NextFlag => self.jump_to_flag(true),
            Action::PrevFlag => self.jump_to_flag(false),
            Action::Suggest => self.suggest_here(),
            Action::GoodWord => self.good_word(),
            Action::WrongWord => self.wrong_word(),
            Action::SwitchSpan => self.switch_span(),
            Action::NextPanel => self.move_panel(true),
            Action::PrevPanel => self.move_panel(false),
            Action::Drill => self.drill_here(),
            Action::StartBlock => self.start_block(),
            Action::Suspend if self.overlay().is_some() => self.suspend_listed(None),
            Action::Undo if self.overlay().is_some() => self.suspend_listed(Some(false)),
            Action::Suspend => self.suspend(None),
            Action::Undo => self.suspend(Some(false)),
            Action::Quit => self.quit_app(),
        }
    }

    /// Adds a line to its history, and saves the command history. `:try` lines are never
    /// kept: their word is my attempt, and Up must not show me a spelling to recognise.
    fn remember(&mut self, kind: PromptKind, line: &str) {
        if kind == PromptKind::Command
            && let Ok(Some(parsed)) = commands::parse(line)
            && parsed.info.command == Command::Try
        {
            return;
        }
        self.history.push(kind, line);
        if kind == PromptKind::Command
            && let Some(path) = &self.history_file
            && let Err(e) = self.history.save(path)
        {
            self.error(format!("could not save the command history: {e}"));
        }
    }

    fn edit_prompt(&mut self, edit: impl FnOnce(&mut super::line::LineBuffer)) {
        if let Some(prompt) = &mut self.prompt {
            edit(&mut prompt.line);
            prompt.edited();
        }
    }

    /// Quits. Unsaved changes to a file stop it (`:q!` discards them, through
    /// [`App::quit_writing`]); a draft is saved in the ledger first.
    fn quit_app(&mut self) {
        // Everything open now comes back next time, so it's saved before closing.
        self.save_place();
        self.flush_time();
        // The test's writing task stays open for next time, its text saved.
        if self.test_writing().is_some() {
            if self.writing.as_ref().is_some_and(|w| w.dirty()) && !self.save_writing("", false) {
                return;
            }
        } else if self.writing.is_some() && !self.close_writing(false) {
            return;
        }
        self.close_learning(false);
        self.end_session();
        self.quit = true;
    }

    /// The editor keys go to: the learning list or the writing editor when one is open
    /// (never both), else the answer box.
    fn ed(&self) -> &Editor {
        match (&self.learning, &self.writing) {
            (Some(list), _) => &list.editor,
            (None, Some(writing)) => &writing.editor,
            (None, None) => &self.editor,
        }
    }

    fn ed_mut(&mut self) -> &mut Editor {
        match (&mut self.learning, &mut self.writing) {
            (Some(list), _) => &mut list.editor,
            (None, Some(writing)) => &mut writing.editor,
            (None, None) => &mut self.editor,
        }
    }

    /// An editor is on screen: the learning list, the writing editor, or practice's
    /// answer box.
    fn has_editor(&self) -> bool {
        if self.learning.is_some() || self.writing.is_some() {
            return true;
        }
        // :listen covers practice: its box is there until I press Enter.
        if let Some(listen) = &self.listen {
            return listen.result.is_none();
        }
        self.test.is_some() || self.practice.has_box()
    }

    /// The active editor's contexts: (NORMAL, typing).
    fn editor_contexts(&self) -> (Context, Context) {
        if self.learning.is_some() {
            (Context::Learning, Context::WritingTyping)
        } else if self.writing.is_some() {
            (Context::Writing, Context::WritingTyping)
        } else if self.test.is_some() {
            (Context::Test, Context::TestTyping)
        } else if self.listen.is_some() {
            (Context::Listen, Context::ListenTyping)
        } else {
            (Context::Answer, Context::Typing)
        }
    }

    /// Keys with no box on screen: `:listen`'s result, or a practice screen.
    fn card_context(&self) -> Context {
        if self.listen.is_some() {
            Context::Listen
        } else {
            Context::Card
        }
    }

    /// Closes every view over practice and the editors: help, a word, the report, the
    /// plan, the progress view and the list.
    fn close_overlays(&mut self) {
        self.help = None;
        self.word = None;
        self.report = None;
        self.plan_view = None;
        self.progress = None;
        self.words = None;
    }

    fn calendar(&self) -> Calendar {
        Calendar::new(self.tz.clone(), self.options.day_starts)
    }

    // The command line.

    fn open_prompt(&mut self, kind: PromptKind) {
        self.prompt = Some(Prompt::new(kind));
        // As in vim, starting a command clears the old message.
        self.message = None;
    }

    fn execute(&mut self, line: &str) {
        let parsed = match commands::parse(line) {
            Ok(Some(parsed)) => parsed,
            Ok(None) => return,
            Err(e) => return self.error(e.to_string()),
        };
        let info = parsed.info;
        match info.command {
            // :q closes the view on top first, as in vim (where help is a window): help,
            // the progress view, a word, the list, then the writing editor.
            Command::Quit | Command::WriteQuit | Command::Exit => {
                if self.help.take().is_some()
                    || self.word.take().is_some()
                    || self.report.take().is_some()
                {
                    return;
                }
                if self.plan_view.is_some() {
                    return self.close_plan();
                }
                if self.progress.take().is_some() || self.words.take().is_some() {
                    return;
                }
                if self.learning.is_some() {
                    return self.close_learning(parsed.bang);
                }
                if self.writing.is_some() {
                    return self.quit_writing(info.command, parsed.bang);
                }
                if self.listen.take().is_some() {
                    self.speaker.stop();
                    return self.info("dictation done for now");
                }
                // The run stays unfinished: `:test` carries on from this word.
                if self.test.take().is_some() {
                    return self.info("test paused: :test carries on where you stopped");
                }
                self.quit_app();
            }
            Command::Write => self.write_command(parsed.args, parsed.bang),
            Command::Draft => self.draft_command(parsed.args),
            Command::Edit => self.edit_command(parsed.args, parsed.bang),
            Command::Check if self.learning.is_some() => {
                self.recheck();
                self.info("checked");
            }
            Command::Check => self.check_command(),
            Command::Try => self.try_command(parsed.args),
            Command::Help => {
                let topic = Some(parsed.args).filter(|t| !t.is_empty());
                self.open_help(topic);
            }
            Command::Set => self.set(parsed.args),
            Command::Source => self.source(),
            #[cfg(debug_assertions)]
            Command::Panic => panic!(":panic: testing the terminal restore"),
            Command::Practice => self.practice_command(parsed.args),
            Command::Add => self.add_command(parsed.args, false),
            // `:learn` with no word: the learning list (and on the list, learn it).
            Command::Learn if parsed.args.is_empty() && self.learning.is_some() => {
                self.learn_list()
            }
            Command::Learn if parsed.args.is_empty() => self.open_learning(""),
            Command::Learn => self.add_command(parsed.args, true),
            Command::Learning => self.open_learning(""),
            Command::Words => self.open_words(),
            Command::Today => self.open_progress(),
            Command::Slips => self.open_slips(),
            Command::Test => self.test_command(parsed.args),
            Command::Plan => self.plan_command(parsed.args),
            Command::Export => self.export_command(parsed.args),
            Command::Import => self.import_command(parsed.args),
            Command::Listen => self.listen_command(parsed.args),
        }
    }

    fn open_help(&mut self, topic: Option<&str>) {
        let mut view = HelpView::new(self.help_doc());
        if let Some(topic) = topic
            && !view.open_topic(topic)
        {
            return self.error(format!("no help for {topic}"));
        }
        self.help = Some(view);
    }

    fn help_doc(&self) -> HelpDoc {
        HelpDoc::build(&self.keymap, &self.options, &self.config, &self.paths)
    }

    /// `:set a=1 b=2` sets options; `:set a?` (or `:set a`) shows one.
    fn set(&mut self, args: &str) {
        if args.is_empty() {
            return self.error("usage: :set {option}={value} or :set {option}?".into());
        }
        let mut shown = Vec::new();
        let mut problem = None;
        for item in args.split_whitespace() {
            let name = match item.split_once('=') {
                Some((name, value)) => match self.options.set_from_str(name, value) {
                    Ok(()) => name,
                    Err(e) => {
                        problem = Some(e.to_string());
                        break;
                    }
                },
                None => item.trim_end_matches('?'),
            };
            match self.options.get(name) {
                Some(value) => shown.push(format!("{name}={value}")),
                None => {
                    problem = Some(format!("unknown option: {name}"));
                    break;
                }
            }
        }
        // Items before a problem stay set, so they take effect either way.
        self.apply_options();
        match problem {
            Some(problem) => self.error(problem),
            None => self.info(&shown.join(" ")),
        }
    }

    /// `:source`: reload init.lua from scratch (defaults, then the file).
    fn source(&mut self) {
        self.config = config::load(&self.paths.config_file);
        self.options = self.config.options.clone();
        self.load_mappings();
        self.apply_options();
        self.message = config_message(&self.config).or_else(|| {
            Some(Message::Info(if self.paths.config_file.exists() {
                format!("sourced {}", self.paths.config_file.display())
            } else {
                format!(
                    "no config at {}; using defaults",
                    self.paths.config_file.display()
                )
            }))
        });
    }

    /// Makes option changes take effect. (The leader and timeoutlen are read at each
    /// key, so they need nothing here.)
    fn apply_options(&mut self) {
        self.theme = Theme::new(self.options.theme, self.no_color);
        // A new engine order or Piper voice: look for speech again.
        let wanted = (self.options.tts.clone(), self.options.piper_voice.clone());
        if wanted != self.speech_for {
            self.speech_for = wanted;
            self.speaker = crate::speech::Speaker::new(&self.options, self.paths.tts_cache.clone());
            self.told_no_speech = false;
        }
        self.refresh_counts();
        // An open help page shows option values: rebuild it in place.
        if self.help.is_some() {
            let doc = self.help_doc();
            if let Some(help) = &mut self.help {
                help.replace_doc(doc);
            }
        }
    }

    fn search(&mut self, query: String) {
        if query.is_empty() {
            // Plain `/` Enter repeats the last search, as in vim.
            return self.search_again(true);
        }
        self.last_search = Some(query);
        self.search_again(true);
    }

    fn search_again(&mut self, forward: bool) {
        if self.help.is_none() && self.words.is_some() {
            return self.search_list(forward);
        }
        let (Some(help), Some(query)) = (&mut self.help, &self.last_search) else {
            if self.last_search.is_none() {
                self.error("no previous search".into());
            }
            return;
        };
        match help.search(query, forward) {
            SearchResult::Found => self.message = Some(Message::Info(format!("/{query}"))),
            SearchResult::Wrapped => {
                let edge = if forward {
                    "hit BOTTOM, continuing at TOP"
                } else {
                    "hit TOP, continuing at BOTTOM"
                };
                self.message = Some(Message::Info(format!("search {edge}")));
            }
            SearchResult::NotFound => {
                let msg = format!("pattern not found: {query}");
                self.error(msg);
            }
        }
    }

    fn refresh_counts(&mut self) {
        self.refresh_plan();
        match status_counts(
            self.ledger.conn(),
            Timestamp::now(),
            &self.calendar(),
            self.new_per_day(),
        ) {
            Ok(counts) => self.counts = counts,
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }

    fn info(&mut self, text: &str) {
        self.message = Some(Message::Info(text.to_string()));
    }

    fn error(&mut self, text: String) {
        self.message = Some(Message::Error(text));
    }

    // Drawing.

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        frame.render_widget(Block::new().style(self.theme.text), area);
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            return self.draw_too_small(frame, area);
        }
        let [main, status_row, command_row] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);

        let column = column(main);
        let today = self.calendar().day_of(Timestamp::now());
        // The report and the plan take the whole pane, like the progress view.
        if self.help.is_none()
            && self.word.is_none()
            && (self.report.is_some() || self.plan_view.is_some())
        {
            let area = main.inner(ratatui::layout::Margin::new(3, 1));
            if let Some(report) = &mut self.report {
                report.render(area, frame.buffer_mut(), &self.theme);
            } else if let Some(view) = &self.plan_view {
                view.render(area, frame.buffer_mut(), &self.theme);
            }
            statusline::render(&self.status(), &self.theme, status_row, frame.buffer_mut());
            return self.draw_command_line(frame, command_row);
        }
        if self.help.is_none()
            && self.word.is_none()
            && let Some((view, progress)) = &self.progress
        {
            let area = main.inner(ratatui::layout::Margin::new(1, 0));
            super::progress::render(
                view,
                progress,
                "Tab span · h l panel · Enter drill · q close",
                area,
                frame.buffer_mut(),
                &self.theme,
            );
            statusline::render(&self.status(), &self.theme, status_row, frame.buffer_mut());
            return self.draw_command_line(frame, command_row);
        }
        match (&mut self.help, &self.word, &mut self.words) {
            (Some(help), _, _) => help.render(column, frame.buffer_mut(), &self.theme),
            (None, Some(word), _) => {
                let lines =
                    super::words::word_lines(word, &self.theme, column.width as usize, today);
                frame.render_widget(Paragraph::new(lines).style(self.theme.text), column);
            }
            (None, None, Some(list)) => list.render(column, frame.buffer_mut(), &self.theme, today),
            (None, None, None) if self.learning.is_some() => self.draw_learning(frame, main),
            (None, None, None) if self.writing.is_some() => self.draw_writing(frame, column),
            (None, None, None) => {
                let view = match (&self.test, &self.listen) {
                    (Some(test), _) => test.view(&self.theme, column.width as usize),
                    (None, Some(listen)) => {
                        listen.view(&self.theme, column.width as usize, self.speed)
                    }
                    (None, None) => self.practice.screen.view(
                        &self.theme,
                        column.width as usize,
                        column.height as usize,
                    ),
                };
                self.draw_practice(frame, column, view)
            }
        }
        if let Some(popup) = &self.popup {
            self.draw_popup(frame, column, popup, " K · any key closes ");
        }
        if let Some(choice) = &self.choice {
            self.draw_popup(frame, column, &choice.lines, choice.title);
        }
        statusline::render(&self.status(), &self.theme, status_row, frame.buffer_mut());
        self.draw_command_line(frame, command_row);
    }

    fn draw_too_small(&self, frame: &mut Frame, area: Rect) {
        let text = format!(
            "Spell Ledger needs at least {MIN_WIDTH}×{MIN_HEIGHT}. This terminal is {}×{}.",
            area.width, area.height
        );
        frame.render_widget(
            Paragraph::new(text)
                .style(self.theme.text)
                .wrap(Wrap { trim: true }),
            area,
        );
    }

    /// A practice or test screen, with the answer box where it goes.
    fn draw_practice(&self, frame: &mut Frame, column: Rect, view: super::practice::View) {
        let mut lines = view.lines;
        let text = self.editor.text();
        if let Some(row) = view.box_row {
            lines[row] = Line::from(vec![
                "▏".into(),
                Span::styled(text.clone(), self.theme.input),
                "▏".into(),
            ]);
        }
        // A long screen on a short terminal scrolls so the box stays in view.
        let height = column.height as usize;
        let scroll = view
            .box_row
            .map_or(0, |row| (row + 1).saturating_sub(height));
        frame.render_widget(
            Paragraph::new(lines)
                .style(self.theme.text)
                .scroll((scroll as u16, 0)),
            column,
        );
        if let Some(row) = view.box_row
            && self.prompt.is_none()
            && self.popup.is_none()
            && self.choice.is_none()
        {
            let before: String = text.chars().take(self.editor.cursor().col).collect();
            let x = column.x + 1 + Line::from(before).width() as u16;
            let y = column.y + (row - scroll) as u16;
            frame.set_cursor_position((x.min(column.right().saturating_sub(1)), y));
        }
    }

    /// `K`'s entry, in a box over the card.
    fn draw_popup(&self, frame: &mut Frame, column: Rect, lines: &[Line<'static>], title: &str) {
        let height = (lines.len() as u16 + 2).min(column.height);
        let area = Rect { height, ..column };
        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new(lines.to_vec())
                .style(self.theme.text)
                .wrap(Wrap { trim: true })
                .block(
                    Block::new()
                        .borders(Borders::ALL)
                        .title(title.to_string())
                        .style(self.theme.text),
                ),
            area,
        );
    }

    fn draw_command_line(&self, frame: &mut Frame, row: Rect) {
        let (line, cursor) = match &self.prompt {
            Some(prompt) => {
                let lead = prompt.kind.lead();
                let line: Vec<char> = lead.chars().chain(prompt.line.text().chars()).collect();
                // The cursor's column counting the lead; one more cell for the cursor
                // itself. Wider than the row: scroll the start off to the left.
                let cursor = lead.chars().count() + prompt.line.before_cursor().chars().count();
                let skip = (cursor + 1).saturating_sub(row.width as usize);
                let shown: String = line[skip.min(line.len())..].iter().collect();
                (Line::from(shown), Some(row.x + (cursor - skip) as u16))
            }
            None => {
                let width = row.width as usize;
                let line = match &self.message {
                    // The spec's hint is 71 columns; the screen can be 60.
                    Some(Message::Info(text))
                        if text == FIRST_RUN_HINT && text.chars().count() > width =>
                    {
                        Line::from(Span::styled(FIRST_RUN_HINT_SHORT, self.theme.info))
                    }
                    Some(Message::Info(text)) => {
                        Line::from(Span::styled(fit(text, width), self.theme.info))
                    }
                    Some(Message::Error(text)) => Line::from(Span::styled(
                        fit(&format!("E: {text}"), width),
                        self.theme.error,
                    )),
                    None => Line::default(),
                };
                (line, None)
            }
        };
        frame.render_widget(Paragraph::new(line).style(self.theme.text), row);
        if let Some(x) = cursor {
            frame.set_cursor_position((x.min(row.right().saturating_sub(1)), row.y));
        }
    }

    fn status(&self) -> Status {
        let (view, position) = match (&self.help, &self.word, &self.words) {
            (Some(help), _, _) => ("help".into(), Some(help.position())),
            (None, Some(_), _) => ("word".into(), None),
            (None, None, _) if self.report.is_some() => ("test report".into(), None),
            (None, None, _) if self.plan_view.is_some() => ("plan".into(), None),
            // The progress view shows its span: today, this week, 30 days, all time.
            (None, None, _) if self.progress.is_some() => {
                let span = self.progress.as_ref().map(|(view, _)| view.span.name());
                (span.unwrap_or("today").into(), None)
            }
            (None, None, Some(list)) => ("words".into(), Some(list.position())),
            (None, None, None) => match (&self.learning, &self.writing) {
                (Some(list), _) => (list.status(), None),
                (None, Some(writing)) => (self.writing_status(writing), Some(writing.position())),
                (None, None) if self.listen.is_some() => {
                    let listen = self.listen.as_ref().expect("listen is open");
                    (
                        "listen".into(),
                        Some((listen.at + 1, listen.sentences.len())),
                    )
                }
                (None, None) if self.test.is_some() => {
                    let answered = self.test.as_ref().map_or(0, |t| t.answered);
                    ("test".into(), Some((answered + 1, spell_core::test::SIZE)))
                }
                (None, None) => ("practice".into(), Some(self.practice.session.position())),
            },
        };
        // vim's showcmd: a pending mapping, or the editor command being typed.
        let pending = keys::display_sequence(&self.pending)
            + &keys::display_sequence(self.ed().pending_keys());
        Status {
            mode: self.mode(),
            view,
            position,
            counts: self.counts,
            pending,
            plan_day: self.plan.map(|(_, n)| n),
        }
    }
}

/// The main column: centred, at most `COLUMN_WIDTH` wide, with a margin on every side.
fn column(main: Rect) -> Rect {
    let inner = main.inner(ratatui::layout::Margin {
        horizontal: 3,
        vertical: 1,
    });
    let width = inner.width.min(COLUMN_WIDTH);
    Rect {
        x: inner.x + (inner.width - width) / 2,
        width,
        ..inner
    }
}

/// Characters an answer can contain: letters, spaces ("a lot"), apostrophes ("it's")
/// and hyphens.
fn is_answer_char(c: char) -> bool {
    c.is_alphabetic() || matches!(c, ' ' | '\'' | '’' | '-')
}

/// Cuts `text` to `width` columns, ending in `…` when something was cut, so a
/// clipped message never looks complete.
pub(super) fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(width.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// What init.lua has to say: the first problem (the rest are in `:help config`),
/// or else what it printed.
fn config_message(config: &Config) -> Option<Message> {
    if let Some(first) = config.problems.first() {
        let more = config.problems.len() - 1;
        return Some(Message::Error(if more == 0 {
            first.clone()
        } else {
            format!("{first} (+{more} more: :help config)")
        }));
    }
    if !config.printed.is_empty() {
        return Some(Message::Info(config.printed.join(" · ")));
    }
    None
}

mod csv_view;
mod flow;
mod learning_view;
mod listen_view;
mod plan_view;
mod progress_view;
mod resume;
mod test_view;
mod try_view;
mod word_views;
mod writing_view;

#[cfg(test)]
mod tests;
