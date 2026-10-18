use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::path::PathBuf;

use crate::tui::commands::COMMANDS;
use crate::tui::practice::Screen;

/// Fixed paths, so screens that show them are the same everywhere.
fn paths() -> Paths {
    Paths {
        config_file: PathBuf::from("/home/me/.config/spell-ledger/init.lua"),
        db_file: PathBuf::from("/home/me/.local/share/spell-ledger/ledger.db"),
        history_file: PathBuf::from("/home/me/.local/state/spell-ledger/history"),
        lex_file: PathBuf::from("/home/me/.local/share/spell-ledger/lex.db"),
        built_lex_file: PathBuf::from("/home/me/.local/share/spell-ledger/lex.db"),
        tts_cache: PathBuf::from("/home/me/.cache/spell-ledger/tts"),
    }
}

/// How the tests start an app: no dictionary data, UTC, colour, the daily queue.
fn setup(ledger: Ledger, paths: Paths, config: Config) -> Setup {
    Setup {
        ledger,
        lexicon: None,
        lex_problem: None,
        paths,
        config,
        tz: TimeZone::UTC,
        no_color: false,
        start: Start::Daily,
        speaker: crate::speech::Speaker::silent(),
    }
}

/// An app that keeps its command history in memory only.
fn app_with(config: Config) -> App {
    let mut ledger = Ledger::open_in_memory().unwrap();
    // As `main` does: the built-in words, and "outline" due first.
    let calendar = Calendar::new(TimeZone::UTC, spell_core::day::DEFAULT_DAY_STARTS);
    spell_core::seed::seed(ledger.conn_mut(), Timestamp::now(), &calendar).unwrap();
    let mut app = App::new(setup(ledger, paths(), config));
    app.history_file = None;
    app
}

fn app() -> App {
    app_with(Config::default())
}

/// An app whose init.lua is `source`.
fn app_with_lua(source: &str) -> App {
    app_with(config::load_str(source, "init.lua"))
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn press_at(app: &mut App, c: char, now: Instant) {
    app.handle_key_at(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), now);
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

fn prompt_text(app: &App) -> String {
    app.prompt.as_ref().expect("a prompt is open").line.text()
}

/// The hint above the box, if any.
fn hint(app: &App) -> Option<String> {
    match &app.practice.screen {
        Screen::Answer(shown) => shown.hint_text(),
        _ => None,
    }
}

fn is_retype(app: &App) -> bool {
    matches!(app.practice.screen, Screen::Retype { .. })
}

/// A temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("spell-tui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn screen(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    terminal.backend().to_string()
}

#[test]
fn opens_in_insert_with_the_first_run_hint() {
    let app = app();
    assert_eq!(app.mode(), Mode::Insert);
    assert_eq!(app.cursor_shape(), Some(CursorShape::Bar));
    assert_eq!(app.message, Some(Message::Info(FIRST_RUN_HINT.into())));
}

#[test]
fn modes_change_the_cursor_shape() {
    let mut app = app();
    type_text(&mut app, "outlin");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.cursor_shape(), Some(CursorShape::Block));
    type_text(&mut app, "r");
    assert_eq!(
        app.cursor_shape(),
        Some(CursorShape::Underline),
        "r waiting for its letter"
    );
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "R");
    assert_eq!(app.cursor_shape(), Some(CursorShape::Underline));
    type_text(&mut app, "e");
    assert_eq!(app.editor.text(), "outlie", "R types over the last letter");
    ctrl(&mut app, '[');
    assert_eq!(app.mode(), Mode::Normal);
    type_text(&mut app, ":");
    assert_eq!(app.cursor_shape(), Some(CursorShape::Bar));
}

#[test]
fn insert_keys_edit_the_answer() {
    let mut app = app();
    type_text(&mut app, "out line");
    ctrl(&mut app, 'w');
    assert_eq!(app.editor.text(), "out ");
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "line");
    assert_eq!(app.editor.text(), "outline");
    ctrl(&mut app, 'u');
    assert_eq!(app.editor.text(), "");
}

#[test]
fn vim_keys_reach_the_editor() {
    let mut app = app();
    type_text(&mut app, "out line");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "0dw");
    assert_eq!(app.editor.text(), "line");
    type_text(&mut app, "u");
    assert_eq!(app.editor.text(), "out line");
    type_text(&mut app, "0fldaw");
    assert_eq!(
        app.editor.text(),
        "out",
        "the last word takes the blank before it"
    );
}

#[test]
fn showcmd_shows_the_editor_command_being_typed() {
    let mut app = app();
    type_text(&mut app, "a b c");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "02d");
    assert_eq!(app.status().pending, "2d");
    type_text(&mut app, "w");
    assert_eq!(app.status().pending, "");
    assert_eq!(app.editor.text(), "c");
}

#[test]
fn colon_while_typing_opens_the_command_line_and_comes_back() {
    let mut app = app();
    type_text(&mut app, "out");
    type_text(&mut app, ":help");
    press(&mut app, KeyCode::Enter);
    assert!(app.help.is_some(), ":help typed straight into the box");
    assert_eq!(
        app.editor.text(),
        "out",
        "nothing was typed into the answer"
    );
    type_text(&mut app, "q");
    assert_eq!(app.mode(), Mode::Insert, "back to typing where I was");
    type_text(&mut app, "line");
    assert_eq!(app.editor.text(), "outline");
}

#[test]
fn only_word_characters_reach_the_answer() {
    let mut app = app();
    type_text(&mut app, "it's 2 a-lot!");
    assert_eq!(app.editor.text(), "it's  a-lot");
}

#[test]
fn esc_always_ends_in_normal() {
    // From a prompt opened while typing.
    let mut first = app();
    type_text(&mut first, ":se");
    press(&mut first, KeyCode::Esc);
    assert_eq!(first.mode(), Mode::Normal);
    // From help opened while typing: q goes back to typing, Esc to NORMAL.
    let mut app = app();
    type_text(&mut app, ":help");
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "q");
    assert_eq!(app.mode(), Mode::Insert);
    type_text(&mut app, ":help");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Esc);
    assert!(app.help.is_none());
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn ctrl_h_is_backspace() {
    let mut app = app();
    type_text(&mut app, "outl");
    ctrl(&mut app, 'h');
    assert_eq!(app.editor.text(), "out");
    type_text(&mut app, ":");
    ctrl(&mut app, 'h');
    assert_eq!(
        app.mode(),
        Mode::Insert,
        "Ctrl-h on an empty prompt leaves it"
    );
}

// Mappings, the leader and timeoutlen.

#[test]
fn jk_takes_back_its_j_and_goes_to_normal() {
    let mut app = app_with_lua("require('spell').keymap.set('i', 'jk', '<Esc>')");
    assert_eq!(
        app.message,
        Some(Message::Info(FIRST_RUN_HINT.into())),
        "no problems"
    );
    let now = Instant::now();
    for c in "outj".chars() {
        press_at(&mut app, c, now);
    }
    assert_eq!(app.editor.text(), "outj", "the j shows at once");
    assert_eq!(app.status().pending, "j");
    press_at(&mut app, 'k', now);
    assert_eq!(app.editor.text(), "out");
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn j_alone_stays_typed_after_the_timeout() {
    let mut app = app_with_lua("require('spell').keymap.set('i', 'jk', '<Esc>')");
    let start = Instant::now();
    press_at(&mut app, 'j', start);
    app.tick(start + Duration::from_millis(999));
    assert_eq!(
        app.status().pending,
        "j",
        "still waiting just before timeoutlen"
    );
    app.tick(start + Duration::from_millis(1000));
    assert_eq!(app.status().pending, "");
    press_at(&mut app, 'k', start + Duration::from_millis(1100));
    assert_eq!(app.editor.text(), "jk", "too late to be a mapping");
    assert_eq!(app.mode(), Mode::Insert);
}

#[test]
fn jj_restarts_the_mapping_on_the_second_j() {
    let mut app = app_with_lua("require('spell').keymap.set('i', 'jk', '<Esc>')");
    let now = Instant::now();
    for c in "jjk".chars() {
        press_at(&mut app, c, now);
    }
    assert_eq!(app.editor.text(), "j");
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn leader_mappings_wait_then_act() {
    let mut app = app();
    press(&mut app, KeyCode::Esc);
    let now = Instant::now();
    press_at(&mut app, ' ', now);
    assert_eq!(app.status().pending, "Space");
    press_at(&mut app, 'h', now);
    assert_eq!(hint(&app).as_deref(), Some("hint: o"));
    assert_eq!(app.status().pending, "");
}

#[test]
fn a_lone_leader_times_out_into_the_editor() {
    let mut app = app();
    type_text(&mut app, "abc");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "0");
    let start = Instant::now();
    press_at(&mut app, ' ', start);
    app.tick(start + Duration::from_secs(1));
    assert_eq!(app.editor.cursor().col, 1, "Space moves right, as in vim");
}

#[test]
fn f_space_finds_a_space_instead_of_starting_the_leader() {
    let mut app = app();
    type_text(&mut app, "a lot");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "0f ");
    assert_eq!(app.editor.cursor().col, 1);
    assert!(app.pending.is_empty());
}

#[test]
fn set_leader_takes_effect_at_once() {
    let mut app = app();
    command(&mut app, "set leader=,");
    type_text(&mut app, ",h");
    assert_eq!(hint(&app).as_deref(), Some("hint: o"));
}

#[test]
fn bad_mappings_are_config_problems() {
    let app = app_with_lua("require('spell').keymap.set('n', 'x', 'fly')");
    assert_eq!(
        app.message,
        Some(Message::Error(
            "keymap.set(\"n\", \"x\"): unknown action: fly (see :help keys)".into()
        ))
    );
}

#[test]
fn speak_keys_say_once_that_there_is_no_speech() {
    let mut app = app();
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " l");
    let why = spell_core::tts::Missing::Engine.message();
    assert_eq!(app.message, Some(Message::Info(why.into())));
    app.message = None;
    type_text(&mut app, " s");
    assert_eq!(app.message, None, "said once");
}

// The command line.

#[test]
fn pastes_reach_the_command_line_only() {
    let mut app = app();
    app.handle_event(Event::Paste("definitely".into()));
    assert_eq!(app.editor.text(), "", "answers are typed, never pasted");
    type_text(&mut app, ":");
    app.handle_event(Event::Paste("set session_size=30\nquit".into()));
    assert_eq!(prompt_text(&app), "set session_size=30");
}

#[test]
fn tab_completes_and_up_recalls() {
    let mut app = app();
    command(&mut app, "set theme=catppuccin");
    type_text(&mut app, ":se");
    press(&mut app, KeyCode::Tab);
    assert_eq!(prompt_text(&app), "set");
    type_text(&mut app, " sess");
    press(&mut app, KeyCode::Tab);
    assert_eq!(prompt_text(&app), "set session_size");
    ctrl(&mut app, 'u');
    type_text(&mut app, "set");
    press(&mut app, KeyCode::Up);
    assert_eq!(prompt_text(&app), "set theme=catppuccin");
}

#[test]
fn every_unbuilt_command_names_its_milestone() {
    for info in COMMANDS.iter().filter(|c| c.arrives.is_some()) {
        let mut app = app();
        let line = if info.args.starts_with('<') {
            format!("{} x", info.name)
        } else {
            info.name.to_string()
        };
        command(&mut app, &line);
        let Some(Message::Error(text)) = &app.message else {
            panic!(":{} gave {:?}", info.name, app.message)
        };
        assert!(text.contains("arrives in M"), ":{} said {text}", info.name);
        assert!(!app.should_quit());
    }
}

#[test]
fn write_has_nothing_to_write_and_wq_closes() {
    let mut first = app();
    command(&mut first, "w");
    assert!(matches!(&first.message, Some(Message::Error(t)) if t.starts_with("nothing to write")));
    assert!(!first.should_quit());
    for line in ["wq", "x", "xit"] {
        let mut app = app();
        command(&mut app, line);
        assert!(app.should_quit(), ":{line}");
    }
}

#[test]
fn the_hint_is_shown_once_per_ledger() {
    let app = app();
    assert_eq!(app.ledger.meta(WELCOMED).unwrap().as_deref(), Some("1"));
    let ledger = Ledger::open_in_memory().unwrap();
    ledger.set_meta(WELCOMED, "1").unwrap();
    let again = App::new(setup(ledger, paths(), Config::default()));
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
            _ => ":se[t]",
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
    let wrapped = app.message == Some(Message::Info("search hit BOTTOM, continuing at TOP".into()));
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
    assert_eq!(app.mode(), Mode::Command);
    assert_eq!(app.editor.text(), "outl", "the colon wasn't typed");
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
        Some(Message::Error(
            "ambiguous command: s (sl[ips], se[t], so[urce])".into()
        ))
    );
    assert!(!app.should_quit());
}

#[test]
fn backspace_on_an_empty_prompt_leaves_it() {
    let mut app = app();
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, ":");
    assert_eq!(app.mode(), Mode::Command);
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.mode(), Mode::Normal);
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
    assert_eq!(
        app.status().pending,
        "",
        "gG: g is dropped, G still goes to the bottom"
    );
    assert!(app.status().position.unwrap().0 > 1);
    type_text(&mut app, "gg");
    assert_eq!(app.status().position.unwrap().0, 1);
    type_text(&mut app, "jjj");
    assert_eq!(app.status().position.unwrap().0, 4);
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
    let app = app_with_lua("require('spell').opt.retention = 5");
    assert_eq!(
        app.message,
        Some(Message::Error(
            "init.lua: invalid value for retention: 5 (expected a number from 0.70 to 0.99)".into()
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

// Regressions from the M1 review.

#[test]
fn a_key_that_breaks_a_mapping_still_counts() {
    // <Space> then `:`: the space moves the cursor, then `:` opens the command line.
    let mut colon = app();
    type_text(&mut colon, "abc");
    press(&mut colon, KeyCode::Esc);
    type_text(&mut colon, "0 :");
    assert_eq!(colon.mode(), Mode::Command);
    // <Space> then Enter submits.
    let mut enter = app();
    type_text(&mut enter, "abc");
    press(&mut enter, KeyCode::Esc);
    type_text(&mut enter, " ");
    press(&mut enter, KeyCode::Enter);
    assert!(is_retype(&enter), "abc was checked, and it's wrong");
    // On the help page, `g` then Esc or q still closes it.
    for close in [KeyCode::Esc, KeyCode::Char('q')] {
        let mut help = app();
        command(&mut help, "help");
        type_text(&mut help, "g");
        press(&mut help, close);
        assert!(help.help.is_none(), "g then {close:?}");
    }
}

#[test]
fn jk_in_replace_takes_back_its_j() {
    let mut app = app_with_lua("require('spell').keymap.set('i', 'jk', '<Esc>')");
    type_text(&mut app, "outline");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "0Rjk");
    assert_eq!(app.editor.text(), "outline");
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn a_mapping_that_starts_with_backspace_is_no_crash() {
    let mut app = app_with_lua("require('spell').keymap.set('i', '<BS>x', '<Esc>')");
    type_text(&mut app, "ab");
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "x");
    assert_eq!(app.editor.text(), "a");
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn q_closes_help_before_it_quits() {
    for line in ["q", "wq", "x"] {
        let mut app = app();
        command(&mut app, "help");
        // Typed on the help page itself (command() would press Esc first).
        type_text(&mut app, &format!(":{line}"));
        press(&mut app, KeyCode::Enter);
        assert!(app.help.is_none(), ":{line} closed help");
        assert!(!app.should_quit(), ":{line} didn't quit from help");
        command(&mut app, line);
        assert!(app.should_quit(), ":{line} quits from the answer box");
    }
}

#[test]
fn tab_after_leading_spaces_completes_a_command() {
    let mut app = app();
    type_text(&mut app, ":  se");
    press(&mut app, KeyCode::Tab);
    assert_eq!(prompt_text(&app), "  set");
}

#[test]
fn enter_submits_even_halfway_through_a_command() {
    let mut app = app();
    type_text(&mut app, "abc");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "2d");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.status().pending, "");
    assert!(is_retype(&app), "abc was checked as it was");
}

#[test]
fn command_history_survives_a_restart_but_try_is_never_kept() {
    let dir = std::env::temp_dir().join(format!("spell-app-history-{}", std::process::id()));
    let paths = Paths {
        history_file: dir.join("history"),
        lex_file: dir.join("lex.db"),
        built_lex_file: dir.join("lex.db"),
        ..paths()
    };
    let start = |paths: &Paths| {
        let ledger = Ledger::open_in_memory().unwrap();
        App::new(setup(ledger, paths.clone(), Config::default()))
    };
    let mut first = start(&paths);
    command(&mut first, "set leader=,");
    command(&mut first, "try seperate");
    type_text(&mut first, ":");
    press(&mut first, KeyCode::Up);
    assert_eq!(
        prompt_text(&first),
        "set leader=,",
        ":try isn't in the history"
    );

    let mut second = start(&paths);
    type_text(&mut second, ":");
    press(&mut second, KeyCode::Up);
    assert_eq!(
        prompt_text(&second),
        "set leader=,",
        "kept between sessions"
    );
    let saved = std::fs::read_to_string(&paths.history_file).unwrap();
    assert!(!saved.contains("seperate"), "{saved}");
    std::fs::remove_dir_all(&dir).unwrap();
}

mod capture;
mod learning;
mod m6;
mod m7;
mod practice;
mod resume;
mod today;
mod writing;
