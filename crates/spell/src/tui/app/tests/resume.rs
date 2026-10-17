//! Resume: quitting (or being killed) and coming back exactly where I was.

use super::*;
use crate::editor::{EditMode, Pos};
use spell_core::practice::{Show, Showing};

/// Starts again on the same ledger, as `start` (plain `spell`: [`Start::Resume`]).
/// Whatever wasn't saved by then is lost, as when a terminal is killed.
fn restart_as(app: App, start: Start) -> App {
    let mut setup = setup(app.ledger, paths(), Config::default());
    setup.lexicon = app.lexicon;
    setup.start = start;
    let mut app = App::new(setup);
    app.history_file = None;
    app
}

fn restart(app: App) -> App {
    restart_as(app, Start::Resume)
}

/// The terminal dies a while after the last key: the change waiting is saved first.
fn kill(mut app: App) -> App {
    app.tick(Instant::now() + Duration::from_secs(10));
    restart(app)
}

fn answer(app: &mut App, text: &str) {
    type_text(app, text);
    press(app, KeyCode::Enter);
}

fn word(app: &App) -> String {
    app.shown().expect("a card on screen").card.headword.clone()
}

fn info(app: &App) -> String {
    match &app.message {
        Some(Message::Info(text)) => text.clone(),
        other => panic!("not an info message: {other:?}"),
    }
}

fn count(app: &App, sql: &str) -> i64 {
    app.ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Edits the saved place's JSON, as an older or damaged one would be.
fn edit_place(app: &App, edit: impl FnOnce(&mut serde_json::Value)) {
    let text = app
        .ledger
        .meta("resume")
        .unwrap()
        .expect("a place is saved");
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    edit(&mut value);
    app.ledger.set_meta("resume", &value.to_string()).unwrap();
}

#[test]
fn quitting_mid_batch_comes_back_to_the_same_card_and_reshows() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    // A new word in Study: look, then copy it. It comes back as Recall 3–7 cards on.
    let studied = app.shown().unwrap().card.word_id;
    press(&mut app, KeyCode::Enter);
    let w = word(&app);
    answer(&mut app, &w);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "ab");
    let (on_screen, session) = (word(&app), app.practice.session.clone());
    let answers = count(&app, "SELECT COUNT(*) FROM attempts");
    ctrl(&mut app, 'c');
    assert!(app.should_quit());

    let mut app = restart(app);
    assert!(matches!(app.practice.screen, Screen::Answer(_)));
    assert_eq!(word(&app), on_screen);
    assert_eq!(app.practice.session, session, "the same order and re-shows");
    assert_eq!(app.editor.text(), "ab", "what I'd typed");
    assert_eq!(app.mode(), Mode::Insert);
    assert_eq!(info(&app), "resumed: practice 3/20");
    assert_eq!(count(&app, "SELECT COUNT(*) FROM attempts"), answers);
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM sessions"),
        2,
        "a sitting of its own"
    );

    // The studied word still comes back as Recall within the batch.
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('S'));
    let mut came_back = false;
    for _ in 0..40 {
        match &app.practice.screen {
            Screen::Answer(s) | Screen::Look(s)
                if s.show
                    == (Show {
                        word_id: studied,
                        showing: Showing::AfterStudy,
                    }) =>
            {
                came_back = true;
                break;
            }
            Screen::Look(_) | Screen::Result { .. } => press(&mut app, KeyCode::Enter),
            Screen::Answer(_) => {
                let w = word(&app);
                answer(&mut app, &w);
            }
            _ => break,
        }
    }
    assert!(came_back, "the re-show survived the restart");
}

#[test]
fn a_result_comes_back_without_grading_twice() {
    let mut app = app();
    answer(&mut app, "outline");
    let Screen::Result { outcome, .. } = &app.practice.screen else {
        panic!("a result")
    };
    let outcome = outcome.clone();
    command(&mut app, "q");
    let mut app = restart(app);
    let Screen::Result { outcome: back, .. } = &app.practice.screen else {
        panic!("the result again")
    };
    assert_eq!(*back, outcome);
    assert_eq!(count(&app, "SELECT COUNT(*) FROM reviews"), 1);
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.practice.screen, Screen::Look(_)), "and on");
    assert_eq!(count(&app, "SELECT COUNT(*) FROM reviews"), 1);
}

#[test]
fn a_retype_comes_back_with_its_box() {
    let mut app = app();
    answer(&mut app, "outlyne");
    assert!(is_retype(&app));
    // A word missed before is looked at first, then covered: Enter opens the box.
    if matches!(app.practice.screen, Screen::Retype { looking: true, .. }) {
        press(&mut app, KeyCode::Enter);
    }
    type_text(&mut app, "out");
    let app = kill(app);
    assert!(is_retype(&app));
    assert_eq!(app.editor.text(), "out");
}

#[test]
fn a_killed_draft_keeps_its_text_cursor_and_timer() {
    let mut app = app();
    command(&mut app, "draft 15m");
    type_text(&mut app, "Half a sentence");
    let app = kill(app);
    let writing = app.writing.as_ref().expect("the draft is back");
    assert_eq!(writing.editor.text(), "Half a sentence");
    assert_eq!(writing.editor.cursor(), Pos::new(0, 15), "at the end");
    assert_eq!(writing.editor.mode(), EditMode::Insert);
    assert!(writing.dirty(), "never saved with :w, so still unsaved");
    assert!(
        matches!(writing.source, crate::tui::writing::Source::Draft { targets, .. }
        if targets.secs == Some(900))
    );
    assert_eq!(info(&app), "resumed: practice 1/20 · draft");
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM writings"),
        1,
        "the same row"
    );
}

#[test]
fn a_quit_draft_is_measured_and_reopened_in_its_row() {
    let mut app = app();
    command(&mut app, "draft");
    type_text(&mut app, "My words.");
    ctrl(&mut app, 'c');
    assert_eq!(
        count(
            &app,
            "SELECT COUNT(*) FROM writings WHERE ended_at IS NOT NULL"
        ),
        1,
        "measured on quitting"
    );
    let mut app = restart(app);
    assert_eq!(app.writing.as_ref().unwrap().editor.text(), "My words.");
    assert_eq!(
        count(&app, "SELECT COUNT(*) FROM writings WHERE ended_at IS NULL"),
        1,
        "open again"
    );
    command(&mut app, "q");
    assert!(app.writing.is_none());
    assert_eq!(count(&app, "SELECT COUNT(*) FROM writings"), 1);
    let app = restart(app);
    assert!(app.writing.is_none(), "closed with :q, so it stays closed");
}

#[test]
fn a_new_day_builds_todays_queue_but_keeps_the_draft() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    command(&mut app, "draft");
    type_text(&mut app, "Still here");
    ctrl(&mut app, 'c');
    edit_place(&app, |place| place["practice"]["day"] = "2000-01-01".into());
    let app = restart(app);
    assert_eq!(app.practice.session.position().0, 1, "a new batch");
    assert_eq!(app.writing.as_ref().unwrap().editor.text(), "Still here");
    assert_eq!(info(&app), "resumed: draft · a new day: today's queue");
}

#[test]
fn a_deleted_word_is_skipped() {
    let mut app = app();
    let id = app.shown().unwrap().card.word_id;
    ctrl(&mut app, 'c');
    app.ledger
        .conn()
        .execute("UPDATE words SET deleted_at = 1 WHERE id = ?1", [id])
        .unwrap();
    let app = restart(app);
    assert_ne!(app.shown().unwrap().card.word_id, id);
    assert!(
        info(&app).contains("changed or deleted: on to the next"),
        "{}",
        info(&app)
    );
}

#[test]
fn a_file_comes_back_at_its_cursor_unless_it_changed() {
    let dir = TempDir::new("resume-file");
    let path = dir.0.join("note.txt");
    std::fs::write(&path, "First line\nSecond line\n").unwrap();
    let mut app = app();
    command(&mut app, &format!("e {}", path.display()));
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "jw");
    ctrl(&mut app, 'c');
    let stored = app.ledger.meta("resume").unwrap().unwrap();
    assert!(!stored.contains("Second"), "a checked text is never stored");

    let mut app = restart(app);
    let writing = app.writing.as_ref().expect("the file is back");
    assert_eq!(writing.editor.cursor(), Pos::new(1, 7));
    assert_eq!(info(&app), "resumed: practice 1/20 · note.txt");

    ctrl(&mut app, 'c');
    std::fs::write(&path, "Changed by someone else\n").unwrap();
    let mut app = restart(app);
    let writing = app.writing.as_ref().expect("opened fresh");
    assert_eq!(writing.editor.text(), "Changed by someone else");
    assert_eq!(writing.editor.cursor(), Pos::new(0, 0));
    assert!(info(&app).contains("note.txt changed since you left: opened fresh"));

    ctrl(&mut app, 'c');
    std::fs::remove_file(&path).unwrap();
    let app = restart(app);
    assert!(app.writing.is_none());
    assert!(info(&app).contains("note.txt is gone: not reopened"));
}

#[test]
fn unsaved_edits_to_a_file_stop_the_quit() {
    let dir = TempDir::new("resume-dirty");
    let path = dir.0.join("note.txt");
    std::fs::write(&path, "Text\n").unwrap();
    let mut app = app();
    command(&mut app, &format!("e {}", path.display()));
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "x");
    ctrl(&mut app, 'c');
    assert!(!app.should_quit());
    assert!(matches!(&app.message, Some(Message::Error(e)) if e.starts_with("E37")));
}

#[test]
fn text_from_stdin_does_not_come_back() {
    let mut app = app();
    app.open_text(None, "Pasted text\n", false);
    press(&mut app, KeyCode::Esc);
    let app = kill(app);
    assert!(app.writing.is_none());
}

#[test]
fn the_learning_list_and_progress_view_come_back() {
    let mut app = app();
    command(&mut app, "learning");
    type_text(&mut app, "serendipity");
    let mut app = kill(app);
    let list = app.learning.as_ref().expect("the list is back");
    assert_eq!(list.editor.text(), "serendipity");
    assert!(list.editor.mode().is_typing());

    command(&mut app, "q");
    command(&mut app, "today");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('l'));
    let view = app.progress.as_ref().unwrap().0;
    ctrl(&mut app, 'c');
    let app = restart(app);
    assert_eq!(app.progress.as_ref().map(|(v, _)| *v), Some(view));
}

#[test]
fn fresh_and_practice_start_a_new_session() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    ctrl(&mut app, 'c');
    let mut app = restart_as(app, Start::Daily);
    assert_eq!(app.practice.session.position().0, 1);
    assert!(app.message.is_none() || !info(&app).contains("practice"));
    command(&mut app, "practice");
    assert_eq!(app.practice.session.position().0, 1);
}

#[test]
fn a_damaged_or_older_place_is_ignored() {
    let mut app = app();
    ctrl(&mut app, 'c');
    app.ledger.set_meta("resume", "{not json").unwrap();
    let mut app = restart(app);
    assert!(matches!(app.practice.screen, Screen::Answer(_)));
    assert_eq!(
        info(&app),
        "couldn't read where you left off: starting afresh"
    );
    ctrl(&mut app, 'c');
    edit_place(&app, |place| place["version"] = 0.into());
    let mut app = restart(app);
    assert!(info(&app).contains("saved by another version"));
    ctrl(&mut app, 'c');
    edit_place(&app, |place| {
        place["practice"]["session"] = "nonsense".into()
    });
    let app = restart(app);
    assert!(info(&app).contains("couldn't read"));
}

#[test]
fn nothing_changed_writes_nothing() {
    // The app writes only what changed (`spell today` and the CLI never start one).
    let mut app = app();
    let before = app.ledger.meta("resume").unwrap();
    app.note_change(Instant::now());
    assert_eq!(app.ledger.meta("resume").unwrap(), before);
}
