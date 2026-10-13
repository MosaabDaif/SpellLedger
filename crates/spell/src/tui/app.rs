//! The app: state, key handling and drawing.
//!
//! Nothing here touches the real terminal, so tests drive it by feeding key events
//! and rendering into ratatui's `TestBackend`.
//!
//! M0 has no practice yet. The main pane holds a stand-in answer box so the modes,
//! cursor shapes, statusline and command line can be tried for real.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};
use spell_core::day::Calendar;
use spell_core::db::Ledger;
use spell_core::options::Options;
use spell_core::paths::Paths;
use spell_core::status::{StatusCounts, status_counts};

use super::commands::{self, Command};
use super::help::{HelpDoc, HelpView, SearchResult};
use super::keys::{self, Action, Context, Key, Keymap, Lookup};
use super::line::LineBuffer;
use super::mode::{CursorShape, Mode};
use super::statusline::{self, Status};
use super::theme::Theme;
use crate::config::{self, Config};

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
    mode: Mode,
    /// The M0 stand-in for the answer box.
    answer: LineBuffer,
    /// Open while `:help` is showing; it covers the main pane.
    help: Option<HelpView>,
    /// The text after `:` or `/` while typing a command or search.
    prompt: LineBuffer,
    message: Option<Message>,
    /// Keys of an unfinished sequence (`g` of `gg`), shown in the statusline.
    pending: Vec<Key>,
    last_search: Option<String>,
    /// The answer box's mode before a prompt or help opened, to go back to after.
    /// Typing `:help` while answering returns to INSERT, not to NORMAL.
    resume: Mode,
    counts: StatusCounts,
    quit: bool,
}

impl App {
    pub fn new(ledger: Ledger, paths: Paths, config: Config, tz: TimeZone, no_color: bool) -> App {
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
            mode: Mode::Insert,
            answer: LineBuffer::default(),
            help: None,
            prompt: LineBuffer::default(),
            message: None,
            pending: Vec::new(),
            last_search: None,
            resume: Mode::Insert,
            counts: StatusCounts::default(),
            quit: false,
        };
        app.refresh_counts();
        // Config problems first, then a ledger error from refresh_counts, then the hint.
        app.message = config_message(&app.config).or(app.message.take());
        if app.message.is_none() {
            app.welcome();
        }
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

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// The cursor shape for the current mode, or `None` when no cursor is shown.
    pub fn cursor_shape(&self) -> Option<CursorShape> {
        match (self.mode, &self.help) {
            (Mode::Normal, Some(_)) => None,
            (mode, _) => Some(mode.cursor_shape()),
        }
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.handle_key(key),
            // Answers are typed, never pasted, so a paste only reaches the command line
            // (its first line: Enter would run it).
            Event::Paste(text) if matches!(self.mode, Mode::Command | Mode::Search) => {
                text.lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .for_each(|c| self.prompt.insert(c));
            }
            Event::Paste(_) => {}
            // A resize needs nothing: the next draw uses the new size.
            _ => {}
        }
    }

    pub fn handle_key(&mut self, mut event: KeyEvent) {
        // A terminal sends Alt-x as ESC then x, so a fast Esc followed by `:` (or two
        // keys that arrive in one read over SSH or through tmux) reaches us as Alt-:.
        // Nothing is bound to Alt, so split it back into Esc and the key.
        if event.modifiers.contains(KeyModifiers::ALT) {
            self.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            event.modifiers.remove(KeyModifiers::ALT);
        }
        let key = Key::from_event(event);
        if let Lookup::Found(action) = self.keymap.lookup(Context::Everywhere, &[key]) {
            return self.run(action);
        }
        match self.mode {
            Mode::Command | Mode::Search => self.prompt_key(key),
            Mode::Insert | Mode::Replace => self.typing_key(key),
            Mode::Normal => self.normal_key(key),
        }
    }

    /// INSERT and REPLACE in the answer box: bound keys act, letters are typed.
    fn typing_key(&mut self, key: Key) {
        if let Lookup::Found(action) = self.keymap.lookup(Context::Typing, &[key]) {
            return self.run(action);
        }
        match key.code {
            // Answers are words: digits and other punctuation are dropped.
            KeyCode::Char(c) if key.ctrl || !is_answer_char(c) => {}
            KeyCode::Char(c) if self.mode == Mode::Replace => self.answer.overwrite(c),
            KeyCode::Char(c) => self.answer.insert(c),
            _ => {}
        }
    }

    /// The `:` and `/` lines: bound keys act, anything else is typed.
    fn prompt_key(&mut self, key: Key) {
        if let Lookup::Found(action) = self.keymap.lookup(Context::Prompt, &[key]) {
            return self.run(action);
        }
        if let KeyCode::Char(c) = key.code
            && !key.ctrl
        {
            self.prompt.insert(c);
        }
    }

    /// NORMAL: keys collect until they make a binding (`gg`) or can't.
    fn normal_key(&mut self, key: Key) {
        let context = if self.help.is_some() {
            Context::Help
        } else {
            Context::Answer
        };
        self.pending.push(key);
        match self.keymap.lookup(context, &self.pending) {
            Lookup::Found(action) => {
                self.pending.clear();
                self.run(action);
            }
            Lookup::Pending => {}
            // An unknown sequence is dropped, as in vim.
            Lookup::NotFound => self.pending.clear(),
        }
    }

    /// Does what a key is bound to. Editing actions work on the prompt while one is
    /// open, otherwise on the answer box.
    fn run(&mut self, action: Action) {
        let in_prompt = matches!(self.mode, Mode::Command | Mode::Search);
        let typing = matches!(self.mode, Mode::Insert | Mode::Replace);
        match action {
            Action::Insert => self.mode = Mode::Insert,
            Action::Append => {
                self.answer.right();
                self.mode = Mode::Insert;
            }
            Action::InsertAtStart => {
                self.answer.home();
                self.mode = Mode::Insert;
            }
            Action::AppendAtEnd => {
                self.answer.end();
                self.mode = Mode::Insert;
            }
            Action::Replace => self.mode = Mode::Replace,
            Action::Left if in_prompt => self.prompt.left(),
            Action::Left => self.answer.left(),
            Action::Right if in_prompt => self.prompt.right(),
            Action::Right => {
                self.answer.right();
                if !typing {
                    self.answer.clamp_to_last_char();
                }
            }
            Action::LineStart if in_prompt => self.prompt.home(),
            Action::LineStart => self.answer.home(),
            Action::LineEnd if in_prompt => self.prompt.end(),
            Action::LineEnd => {
                self.answer.end();
                if !typing {
                    self.answer.clamp_to_last_char();
                }
            }
            // Backspace on an empty prompt leaves it, as in vim.
            Action::Backspace if in_prompt && self.prompt.is_empty() => {
                self.close_prompt(self.resume_mode())
            }
            Action::Backspace if in_prompt => self.prompt.backspace(),
            // In REPLACE, Backspace steps back over what was typed.
            Action::Backspace if self.mode == Mode::Replace => self.answer.left(),
            Action::Backspace => self.answer.backspace(),
            Action::DeleteWord if in_prompt => self.prompt.delete_word_before(),
            Action::DeleteWord => self.answer.delete_word_before(),
            Action::DeleteToStart if in_prompt => self.prompt.delete_to_start(),
            Action::DeleteToStart => self.answer.delete_to_start(),
            Action::Submit => self.submit(),
            Action::Run => {
                let text = self.prompt.text();
                let mode = self.mode;
                self.close_prompt(self.resume_mode());
                if mode == Mode::Command {
                    self.execute(&text);
                } else {
                    self.search(text);
                }
            }
            // Esc (and Ctrl-[) always end in NORMAL, wherever they're pressed.
            Action::Normal if in_prompt => self.close_prompt(Mode::Normal),
            Action::Normal if typing => {
                self.mode = Mode::Normal;
                // Like vim, leaving INSERT puts the cursor on the last letter typed.
                self.answer.left();
                self.answer.clamp_to_last_char();
            }
            Action::Normal => {
                self.help = None;
                self.mode = Mode::Normal;
            }
            Action::CommandLine => self.open_prompt(Mode::Command),
            Action::Search => self.open_prompt(Mode::Search),
            Action::Help => {
                self.resume = self.mode;
                self.open_help(None);
            }
            Action::Close => {
                self.help = None;
                self.mode = self.resume;
            }
            Action::Down => self.scroll_help(|h| h.scroll_by(1)),
            Action::Up => self.scroll_help(|h| h.scroll_by(-1)),
            Action::HalfPageDown => self.scroll_help(|h| h.scroll_by(h.half_page())),
            Action::HalfPageUp => self.scroll_help(|h| h.scroll_by(-h.half_page())),
            Action::Top => self.scroll_help(HelpView::scroll_to_top),
            Action::Bottom => self.scroll_help(HelpView::scroll_to_bottom),
            Action::SearchNext => self.search_again(true),
            Action::SearchPrev => self.search_again(false),
            Action::Quit => self.quit = true,
        }
    }

    fn scroll_help(&mut self, f: impl FnOnce(&mut HelpView)) {
        if let Some(help) = &mut self.help {
            f(help);
        }
    }

    /// M0 has nothing to check answers against yet.
    fn submit(&mut self) {
        if !self.answer.is_empty() {
            self.message = Some(Message::Info(
                "Answers are checked from M2 on; this box is the M0 stand-in".into(),
            ));
        }
    }

    // The command line.

    fn open_prompt(&mut self, mode: Mode) {
        if self.help.is_none() {
            self.resume = self.mode;
        }
        self.prompt.clear();
        self.mode = mode;
        // As in vim, starting a command clears the old message.
        self.message = None;
    }

    /// Where Enter (or Backspace on an empty line) goes back to: NORMAL on the help
    /// page, otherwise the answer box's mode before the prompt opened.
    fn resume_mode(&self) -> Mode {
        if self.help.is_some() {
            Mode::Normal
        } else {
            self.resume
        }
    }

    fn close_prompt(&mut self, to: Mode) {
        self.prompt.clear();
        self.mode = to;
    }

    fn execute(&mut self, line: &str) {
        let parsed = match commands::parse(line) {
            Ok(Some(parsed)) => parsed,
            Ok(None) => return,
            Err(e) => return self.error(e.to_string()),
        };
        match parsed.command {
            Command::Quit => self.quit = true,
            Command::Help => {
                let topic = Some(parsed.args).filter(|t| !t.is_empty());
                self.open_help(topic);
            }
            Command::Set => self.set(parsed.args),
            Command::Source => self.source(),
            #[cfg(debug_assertions)]
            Command::Panic => panic!(":panic: testing the terminal restore"),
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
        self.mode = Mode::Normal;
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
            None => self.message = Some(Message::Info(shown.join(" "))),
        }
    }

    /// `:source`: reload init.lua from scratch (defaults, then the file).
    fn source(&mut self) {
        self.config = config::load(&self.paths.config_file);
        self.options = self.config.options.clone();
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

    /// Makes option changes take effect.
    fn apply_options(&mut self) {
        self.theme = Theme::new(self.options.theme, self.no_color);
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
        match status_counts(
            self.ledger.conn(),
            Timestamp::now(),
            &Calendar::new(self.tz.clone(), self.options.day_starts),
            self.options.new_per_day,
        ) {
            Ok(counts) => self.counts = counts,
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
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
        match &mut self.help {
            Some(help) => help.render(column, frame.buffer_mut(), &self.theme),
            None => self.draw_answer(frame, column),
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

    fn draw_answer(&self, frame: &mut Frame, column: Rect) {
        let note = Line::from(Span::styled(
            "Practice arrives in M2. This is a stand-in answer box.",
            self.theme.dim,
        ));
        let input = Line::from(vec![
            "▏".into(),
            Span::styled(self.answer.text(), self.theme.input),
            "▏".into(),
        ]);
        let lines = vec![note, Line::default(), input];
        frame.render_widget(Paragraph::new(lines).style(self.theme.text), column);
        if self.help.is_none() {
            let x = column.x + 1 + Line::from(self.answer.before_cursor()).width() as u16;
            frame.set_cursor_position((x.min(column.right().saturating_sub(1)), column.y + 2));
        }
    }

    fn draw_command_line(&self, frame: &mut Frame, row: Rect) {
        let (line, cursor) = match self.mode {
            Mode::Command | Mode::Search => {
                let lead = if self.mode == Mode::Command { ':' } else { '/' };
                let line: Vec<char> = std::iter::once(lead)
                    .chain(self.prompt.text().chars())
                    .collect();
                // The cursor's column counting the lead; one more cell for the cursor
                // itself. Wider than the row: scroll the start off to the left.
                let cursor = 1 + self.prompt.before_cursor().chars().count();
                let skip = (cursor + 1).saturating_sub(row.width as usize);
                let shown: String = line[skip.min(line.len())..].iter().collect();
                (Line::from(shown), Some(row.x + (cursor - skip) as u16))
            }
            _ => {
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
        let (view, position) = match &self.help {
            Some(help) => ("help", Some(help.position())),
            None => ("practice", None),
        };
        Status {
            mode: self.mode,
            view,
            position,
            counts: self.counts,
            pending: keys::display_sequence(&self.pending),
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
fn fit(text: &str, width: usize) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;

    fn paths() -> Paths {
        Paths {
            config_file: PathBuf::from("/home/me/.config/spell-ledger/init.lua"),
            db_file: PathBuf::from("/home/me/.local/share/spell-ledger/ledger.db"),
        }
    }

    fn app_with(config: Config) -> App {
        let ledger = Ledger::open_in_memory().unwrap();
        App::new(ledger, paths(), config, TimeZone::UTC, false)
    }

    fn app() -> App {
        app_with(Config::default())
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn ctrl(app: &mut App, c: char) {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    }

    /// Types each character as a key press.
    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    /// From any mode: Esc, then `:` + command + Enter.
    fn command(app: &mut App, line: &str) {
        press(app, KeyCode::Esc);
        type_text(app, ":");
        type_text(app, line);
        press(app, KeyCode::Enter);
    }

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn opens_in_insert_with_the_first_run_hint() {
        let app = app();
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(app.cursor_shape(), Some(CursorShape::Bar));
        assert_eq!(app.message, Some(Message::Info(FIRST_RUN_HINT.into())));
    }

    #[test]
    fn modes_change_the_cursor_shape() {
        let mut app = app();
        type_text(&mut app, "outlin");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.cursor_shape(), Some(CursorShape::Block));
        type_text(&mut app, "R");
        assert_eq!(app.cursor_shape(), Some(CursorShape::Underline));
        type_text(&mut app, "e");
        assert_eq!(app.answer.text(), "outlie", "R types over the last letter");
        ctrl(&mut app, '[');
        assert_eq!(app.mode, Mode::Normal);
        type_text(&mut app, ":");
        assert_eq!(app.cursor_shape(), Some(CursorShape::Bar));
    }

    #[test]
    fn insert_keys_edit_the_answer() {
        let mut app = app();
        type_text(&mut app, "out line");
        ctrl(&mut app, 'w');
        assert_eq!(app.answer.text(), "out ");
        press(&mut app, KeyCode::Backspace);
        type_text(&mut app, "line");
        assert_eq!(app.answer.text(), "outline");
        ctrl(&mut app, 'u');
        assert_eq!(app.answer.text(), "");
    }

    #[test]
    fn colon_while_typing_opens_the_command_line_and_comes_back() {
        let mut app = app();
        type_text(&mut app, "out");
        type_text(&mut app, ":help");
        press(&mut app, KeyCode::Enter);
        assert!(app.help.is_some(), ":help typed straight into the box");
        assert_eq!(
            app.answer.text(),
            "out",
            "nothing was typed into the answer"
        );
        type_text(&mut app, "q");
        assert_eq!(app.mode, Mode::Insert, "back to typing where I was");
        type_text(&mut app, "line");
        assert_eq!(app.answer.text(), "outline");
    }

    #[test]
    fn only_word_characters_reach_the_answer() {
        let mut app = app();
        type_text(&mut app, "it's 2 a-lot!");
        assert_eq!(app.answer.text(), "it's  a-lot");
    }

    #[test]
    fn esc_always_ends_in_normal() {
        // From a prompt opened while typing.
        let mut first = app();
        type_text(&mut first, ":se");
        press(&mut first, KeyCode::Esc);
        assert_eq!(first.mode, Mode::Normal);
        // From help opened while typing: q goes back to typing, Esc to NORMAL.
        let mut app = app();
        type_text(&mut app, ":help");
        press(&mut app, KeyCode::Enter);
        type_text(&mut app, "q");
        assert_eq!(app.mode, Mode::Insert);
        type_text(&mut app, ":help");
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Esc);
        assert!(app.help.is_none());
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn ctrl_h_is_backspace() {
        let mut app = app();
        type_text(&mut app, "outl");
        ctrl(&mut app, 'h');
        assert_eq!(app.answer.text(), "out");
        type_text(&mut app, ":");
        ctrl(&mut app, 'h');
        assert_eq!(
            app.mode,
            Mode::Insert,
            "Ctrl-h on an empty prompt leaves it"
        );
    }

    #[test]
    fn pastes_reach_the_command_line_only() {
        let mut app = app();
        type_text(&mut app, ":");
        app.handle_event(Event::Paste("set session_size=30\nquit".into()));
        assert_eq!(app.prompt.text(), "set session_size=30");
    }

    #[test]
    fn the_hint_is_shown_once_per_ledger() {
        let app = app();
        assert_eq!(app.ledger.meta(WELCOMED).unwrap().as_deref(), Some("1"));
        let ledger = Ledger::open_in_memory().unwrap();
        ledger.set_meta(WELCOMED, "1").unwrap();
        let again = App::new(ledger, paths(), Config::default(), TimeZone::UTC, false);
        assert_eq!(again.message, None);
    }

    #[test]
    fn set_applies_what_came_before_a_bad_item() {
        let mut app = app();
        command(&mut app, "set theme=catppuccin bogus?");
        assert_eq!(
            app.message,
            Some(Message::Error("unknown option: bogus".into()))
        );
        assert_eq!(
            app.theme,
            Theme::new(spell_core::options::Theme::Catppuccin, false)
        );
    }

    #[test]
    fn several_config_problems_show_the_first_and_a_count() {
        let config = config::load_str(
            "local s = require('spell')\ns.opt.retention = 5\ns.opt.sesion_size = 5\nprint('hi')",
            "init.lua",
        );
        let app = app_with(config);
        let Some(Message::Error(text)) = &app.message else {
            panic!("{:?}", app.message)
        };
        assert!(text.ends_with("(+1 more: :help config)"), "{text}");
        let printed = app_with(config::load_str("print('loaded', 1)", "init.lua"));
        assert_eq!(printed.message, Some(Message::Info("loaded 1".into())));
    }

    #[test]
    fn help_topics_land_on_their_heading_at_the_minimum_size() {
        for topic in ["about", "options", "keys", ":set"] {
            let mut app = app();
            command(&mut app, &format!("help {topic}"));
            let shown = screen(&mut app, MIN_WIDTH, MIN_HEIGHT);
            let wanted = match topic {
                "about" => "About",
                "options" => "Options",
                "keys" => "Keys",
                _ => ":set",
            };
            assert!(shown.contains(wanted), ":help {topic}\n{shown}");
        }
    }

    #[test]
    fn n_searches_on_from_what_is_on_screen() {
        let mut app = app();
        command(&mut app, "help");
        screen(&mut app, 80, 24);
        type_text(&mut app, "/quit");
        press(&mut app, KeyCode::Enter);
        screen(&mut app, 80, 24);
        type_text(&mut app, "G");
        screen(&mut app, 80, 24);
        let bottom = app.status().position.unwrap().0;
        type_text(&mut app, "n");
        screen(&mut app, 80, 24);
        let after = app.status().position.unwrap().0;
        let wrapped =
            app.message == Some(Message::Info("search hit BOTTOM, continuing at TOP".into()));
        assert!(
            after >= bottom || wrapped,
            "n jumped back silently: {:?}",
            app.message
        );
    }

    #[test]
    fn long_command_lines_scroll_to_keep_the_cursor_visible() {
        let mut app = app();
        type_text(
            &mut app,
            ":set session_size=30 theme=catppuccin new_per_day=12 retention=0.85",
        );
        let shown = screen(&mut app, MIN_WIDTH, MIN_HEIGHT);
        let last = shown.lines().last().unwrap();
        assert!(last.contains("retention=0.85"), "{last}");
    }

    #[test]
    fn alt_key_is_esc_then_the_key() {
        let mut app = app();
        type_text(&mut app, "outl");
        // What a fast `Esc :` looks like once the terminal has joined the two.
        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::ALT));
        assert_eq!(app.mode, Mode::Command);
        assert_eq!(app.answer.text(), "outl", "the colon wasn't typed");
    }

    #[test]
    fn pastes_are_ignored() {
        let mut app = app();
        app.handle_event(Event::Paste("definitely".into()));
        assert_eq!(app.answer.text(), "");
    }

    #[test]
    fn quitting() {
        for line in ["q", "q!", "quit"] {
            let mut app = app();
            command(&mut app, line);
            assert!(app.should_quit(), ":{line}");
        }
        let mut app = app();
        ctrl(&mut app, 'c');
        assert!(app.should_quit(), "Ctrl-c from INSERT");
    }

    #[test]
    fn command_errors_read_like_vim() {
        let mut app = app();
        command(&mut app, "foo");
        assert_eq!(
            app.message,
            Some(Message::Error("unknown command: foo".into()))
        );
        command(&mut app, "s");
        assert_eq!(
            app.message,
            Some(Message::Error("ambiguous command: s (set, source)".into()))
        );
        assert!(!app.should_quit());
    }

    #[test]
    fn backspace_on_an_empty_prompt_leaves_it() {
        let mut app = app();
        press(&mut app, KeyCode::Esc);
        type_text(&mut app, ":");
        assert_eq!(app.mode, Mode::Command);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn set_changes_and_shows_options() {
        let mut app = app();
        command(&mut app, "set session_size=30 theme=catppuccin");
        assert_eq!(app.options.session_size, 30);
        assert_eq!(
            app.message,
            Some(Message::Info("session_size=30 theme=catppuccin".into()))
        );
        assert_eq!(
            app.theme,
            Theme::new(spell_core::options::Theme::Catppuccin, false)
        );
        command(&mut app, "set retention?");
        assert_eq!(app.message, Some(Message::Info("retention=0.90".into())));
        command(&mut app, "set retention=2");
        assert!(matches!(app.message, Some(Message::Error(_))));
        assert_eq!(app.options.retention, 0.90);
    }

    #[test]
    fn help_opens_scrolls_and_closes() {
        let mut app = app();
        press(&mut app, KeyCode::Esc);
        type_text(&mut app, "?");
        assert!(app.help.is_some());
        assert_eq!(app.cursor_shape(), None, "no cursor on the help page");
        screen(&mut app, 80, 24);
        type_text(&mut app, "g");
        assert_eq!(app.status().pending, "g");
        type_text(&mut app, "G");
        assert_eq!(app.status().pending, "", "gG is not a sequence: dropped");
        type_text(&mut app, "jjj");
        assert_eq!(app.status().position.unwrap().0, 4);
        type_text(&mut app, "gg");
        assert_eq!(app.status().position.unwrap().0, 1);
        type_text(&mut app, "q");
        assert!(app.help.is_none());
    }

    #[test]
    fn help_topics_and_search() {
        let mut app = app();
        command(&mut app, "help nonsense");
        assert_eq!(
            app.message,
            Some(Message::Error("no help for nonsense".into()))
        );
        assert!(app.help.is_none());
        command(&mut app, "help about");
        assert!(app.help.is_some());
        type_text(&mut app, "/retention");
        press(&mut app, KeyCode::Enter);
        assert!(
            matches!(app.message, Some(Message::Info(_))),
            "{:?}",
            app.message
        );
        type_text(&mut app, "/xyzzy");
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.message,
            Some(Message::Error("pattern not found: xyzzy".into()))
        );
    }

    #[test]
    fn config_problems_are_shown_at_start() {
        let config = config::load_str("require('spell').opt.retention = 5", "init.lua");
        let app = app_with(config);
        assert_eq!(
            app.message,
            Some(Message::Error(
                "init.lua: invalid value for retention: 5 (expected a number from 0.70 to 0.99)"
                    .into()
            ))
        );
    }

    #[test]
    fn long_messages_end_in_an_ellipsis() {
        assert_eq!(fit("short", 10), "short");
        assert_eq!(fit("exactly10!", 10), "exactly10!");
        assert_eq!(fit("a bit too long", 10), "a bit too…");
    }

    // Snapshots of the key screens.

    #[test]
    fn snapshot_start() {
        let mut app = app();
        type_text(&mut app, "outl");
        insta::assert_snapshot!(screen(&mut app, 80, 24));
    }

    #[test]
    fn snapshot_minimum_size() {
        let mut app = app();
        insta::assert_snapshot!(screen(&mut app, MIN_WIDTH, MIN_HEIGHT));
    }

    #[test]
    fn snapshot_too_small() {
        let mut app = app();
        insta::assert_snapshot!(screen(&mut app, MIN_WIDTH - 1, MIN_HEIGHT));
    }

    #[test]
    fn snapshot_command_line() {
        let mut app = app();
        press(&mut app, KeyCode::Esc);
        type_text(&mut app, ":set ses");
        insta::assert_snapshot!(screen(&mut app, 80, 24));
    }

    #[test]
    fn snapshot_error() {
        let mut app = app();
        command(&mut app, "foo");
        insta::assert_snapshot!(screen(&mut app, 80, 24));
    }

    #[test]
    fn snapshot_help() {
        let mut app = app();
        command(&mut app, "help");
        insta::assert_snapshot!(screen(&mut app, 80, 40));
    }

    #[test]
    fn snapshot_help_about() {
        let mut app = app();
        command(&mut app, "help about");
        insta::assert_snapshot!(screen(&mut app, 80, 24));
    }
}
