//! M6: `:test`, the 14-day plan and its minutes, and CSV export and import.

use super::*;
use spell_core::plan::Block;

fn info(app: &App) -> String {
    match &app.message {
        Some(Message::Info(text)) => text.clone(),
        other => panic!("not an info message: {other:?}"),
    }
}

fn error(app: &App) -> String {
    match &app.message {
        Some(Message::Error(text)) => text.clone(),
        other => panic!("not an error: {other:?}"),
    }
}

fn count(app: &App, sql: &str) -> i64 {
    app.ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn restart(app: App) -> App {
    let mut setup = setup(app.ledger, paths(), Config::default());
    setup.start = Start::Resume;
    let mut app = App::new(setup);
    app.history_file = None;
    app
}

/// The word on the test card.
fn test_word(app: &App) -> String {
    app.test
        .as_ref()
        .expect("a test card")
        .card
        .headword
        .clone()
}

fn answer(app: &mut App, text: &str) {
    type_text(app, text);
    press(app, KeyCode::Enter);
}

#[test]
fn a_test_measures_then_writes_then_reports() {
    let mut app = app();
    command(&mut app, "test");
    assert_eq!(app.status().position, Some((1, 100)));
    assert_eq!(app.mode(), Mode::Insert);
    let first = test_word(&app);
    answer(&mut app, "qqq");
    assert_eq!(
        app.test.as_ref().unwrap().last,
        Some(false),
        "✗, and nothing more"
    );
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM attempts WHERE context = 'test'"),
        1
    );
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM reviews"),
        0,
        "no FSRS change"
    );

    // Nothing that helps during the test: K and the hint key do nothing.
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "K");
    assert!(app.popup.is_none());
    type_text(&mut app, " h");
    assert!(app.test.is_some());

    // :q pauses it; :test carries on at the same word.
    let second = test_word(&app);
    command(&mut app, "q");
    assert!(app.test.is_none());
    command(&mut app, "test");
    assert_eq!(test_word(&app), second);
    assert!(info(&app).starts_with("back to your test"));

    for _ in 0..99 {
        let word = test_word(&app);
        answer(&mut app, &word);
    }
    assert!(app.test.is_none());
    let writing = app.writing.as_ref().expect("the writing task");
    assert!(writing.test_run.is_some());
    assert_eq!(info(&app), spell_core::test::PROMPT);
    type_text(&mut app, "My week went well.");

    // Only :q ends the task: practice can't close it, and quitting keeps it.
    command(&mut app, "practice");
    assert!(error(&app).contains(":q ends it"));
    ctrl(&mut app, 'c');
    assert!(app.should_quit());
    let mut app = restart(app);
    let writing = app.writing.as_ref().expect("the task is back");
    assert_eq!(writing.editor.text(), "My week went well.");
    assert!(writing.test_run.is_some());

    command(&mut app, "q");
    assert!(app.writing.is_none());
    let report = app.report.as_ref().expect("the report");
    assert_eq!(report.runs.len(), 1);
    assert_eq!((report.runs[0].right, report.runs[0].answered), (99, 100));
    assert_eq!(report.misses.len(), 1);
    assert_eq!(report.misses[0].headword, first);
    assert_eq!(
        count(
            &app,
            "SELECT COUNT(*) FROM sessions WHERE kind = 'test' AND ended_at IS NOT NULL"
        ),
        1
    );
    assert_eq!(
        count(
            &app,
            &format!("SELECT COUNT(*) FROM error_log WHERE headword = '{first}'")
        ),
        1,
        "the miss is in my error log"
    );
    let text = screen(&mut app, 80, 30);
    assert!(text.contains("1 miss, now in your error log"), "{text}");
    command(&mut app, "q");
    assert!(app.report.is_none());
    command(&mut app, "test report");
    assert!(app.report.is_some());
}

#[test]
fn the_plan_starts_on_its_test_and_raises_new_words() {
    let mut app = app();
    command(&mut app, "plan");
    assert!(error(&app).starts_with("no plan running"));
    command(&mut app, "set new_per_day=5");
    command(&mut app, "plan start");
    assert_eq!(app.status().plan_day, Some(1));
    assert_eq!(app.new_per_day(), 15, "at least 15 while a plan runs");
    let view = app.plan_view.as_ref().expect("today's blocks");
    assert_eq!(view.pattern, spell_core::plan::Pattern::Test);
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("day 1 of 14"), "{text}");
    assert!(text.contains("pattern of the day: the test"), "{text}");
    // Enter on the pattern block: day 1's test, run as part of the plan.
    type_text(&mut app, "j");
    press(&mut app, KeyCode::Enter);
    assert!(app.test.is_some());
    assert_eq!(
        count(&app, "SELECT plan_day FROM sessions WHERE kind = 'test'"),
        1
    );
    command(&mut app, "plan stop");
    assert_eq!(app.status().plan_day, None);
    assert_eq!(app.new_per_day(), 5);
}

#[test]
fn a_pack_day_shows_its_rule_card_then_drills_the_pack() {
    let mut app = app();
    command(&mut app, "plan start");
    // Day 1 was yesterday and its test is done: today is day 2.
    app.ledger
        .conn()
        .execute_batch(
            "UPDATE plan_days SET day = '2000-01-01';
             INSERT INTO sessions (kind, started_at, ended_at, plan_day)
             VALUES ('test', strftime('%s','now'), strftime('%s','now'), 1);",
        )
        .unwrap();
    app.refresh_counts();
    command(&mut app, "plan");
    let view = app.plan_view.as_ref().unwrap();
    assert_eq!(view.n, 2);
    let slug = spell_core::plan::pack_of(2).unwrap();
    type_text(&mut app, "j");
    press(&mut app, KeyCode::Enter);
    let card = app
        .plan_view
        .as_ref()
        .unwrap()
        .rule
        .clone()
        .expect("the rule card");
    assert_eq!(card.examples.len(), 2);
    let text = screen(&mut app, 80, 24);
    assert!(text.contains(&card.title), "{text}");
    press(&mut app, KeyCode::Enter);
    assert!(app.plan_view.is_none());
    assert_eq!(app.practice.selection, Selection::Pack(slug));
    // Today is day 2: it's recorded with the first answer.
    assert_eq!(app.status().plan_day, Some(2));
}

#[test]
fn minutes_count_active_time_per_block() {
    let mut app = app();
    let t0 = Instant::now();
    // Practice: 10 s, then 10 s more; then a two-minute pause that doesn't count.
    press_at(&mut app, 'o', t0);
    press_at(&mut app, 'u', t0 + Duration::from_secs(10));
    press_at(&mut app, 't', t0 + Duration::from_secs(20));
    press_at(&mut app, 'l', t0 + Duration::from_secs(140));
    app.flush_time();
    let today = app.calendar().day_of(Timestamp::now());
    let secs = spell_core::plan::seconds(app.ledger.conn(), today).unwrap();
    assert_eq!(secs[0], 20, "reviews: {secs:?}");
    assert_eq!(app.time_block, Some(Block::Reviews));
}

#[test]
fn csv_exports_my_words_and_imports_them() {
    let dir = TempDir::new("csv");
    let mut app = app();
    command(&mut app, "add serendipity | By serendipity, we met.");
    let out = dir.0.join("words.csv");
    command(&mut app, &format!("export csv {}", out.display()));
    assert_eq!(info(&app), format!("exported 1 word to {}", out.display()));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.starts_with("word,definition,sentence,tip\nserendipity,"),
        "{text}"
    );
    command(&mut app, &format!("export csv {}", out.display()));
    assert!(error(&app).starts_with("E13"), "never overwrites");

    let input = dir.0.join("new.csv");
    std::fs::write(&input, "word,definition,sentence,tip\nlucid,clear,,\n,,,\n").unwrap();
    command(&mut app, &format!("import csv {}", input.display()));
    assert_eq!(
        info(&app),
        "imported 1 new · 0 already yours · 1 skipped (line 3: no word)"
    );
    command(&mut app, "import csv");
    assert_eq!(error(&app), "usage: :import csv <path>");
}

#[test]
fn the_test_card_comes_back_after_a_restart() {
    let mut app = app();
    command(&mut app, "test");
    let word = test_word(&app);
    answer(&mut app, "qqq");
    type_text(&mut app, "ab");
    let next = test_word(&app);
    assert_ne!(next, word);
    app.tick(Instant::now() + Duration::from_secs(10));
    let app = restart(app);
    assert_eq!(test_word(&app), next);
    assert_eq!(app.editor.text(), "ab");
    assert!(info(&app).contains("test 2/100"), "{}", info(&app));
}
