//! `:today`, the progress view inside the app.

use super::*;

#[test]
fn today_opens_switches_to_the_week_and_closes() {
    let mut app = app();
    type_text(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    command(&mut app, "today");
    assert_eq!(app.status().view, "today");
    assert_eq!(app.mode(), Mode::Normal);
    let (view, p) = app.progress.as_ref().unwrap();
    assert_eq!(view.span, spell_core::progress::Span::Day);
    assert_eq!((p.reviews, p.right), (1, 1), "the answer just given");
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.progress.as_ref().unwrap().0.span,
        spell_core::progress::Span::Week
    );
    type_text(&mut app, "q");
    assert!(app.progress.is_none());
    assert_eq!(app.status().view, "practice");
}

#[test]
fn q_on_the_command_line_closes_today_before_quitting() {
    let mut app = app();
    command(&mut app, "today");
    type_text(&mut app, ":q");
    press(&mut app, KeyCode::Enter);
    assert!(app.progress.is_none() && !app.should_quit());
}

#[test]
fn words_or_practice_from_today_come_to_the_front() {
    let mut app = app();
    command(&mut app, "today");
    command(&mut app, "words");
    assert!(app.progress.is_none());
    assert_eq!(app.status().view, "words");
    command(&mut app, "today");
    command(&mut app, "practice");
    assert!(app.progress.is_none());
    assert_eq!(app.status().view, "practice");
}

fn info(app: &App) -> String {
    match &app.message {
        Some(Message::Info(text)) => text.clone(),
        other => panic!("not an info message: {other:?}"),
    }
}

/// Two graded misses of `headword` today, as practice would log them.
fn two_misses(app: &App, headword: &str, typed: &str, label: &str) {
    let conn = app.ledger.conn();
    let id: i64 = conn
        .query_row(
            "SELECT id FROM words WHERE headword = ?1",
            [headword],
            |r| r.get(0),
        )
        .unwrap();
    let today = app.calendar().day_of(Timestamp::now());
    for at in [1, 2] {
        // Test values only, so written into the SQL directly.
        let day = spell_core::day::key(today);
        conn.execute_batch(&format!(
            "INSERT INTO attempts (word_id, target, typed, correct, graded, context, labels, at, day)
             VALUES ({id}, '{headword}', '{typed}', 0, 1, 'practice', '[\"{label}\"]', {at}, '{day}')"
        ))
        .unwrap();
    }
}

#[test]
fn slips_opens_on_its_panel_and_enter_drills_the_label() {
    let mut app = app();
    two_misses(&app, "separate", "seperate", "unstressed_vowel");
    command(&mut app, "slips");
    let (view, p) = app.progress.as_ref().unwrap();
    assert_eq!(view.panel, crate::tui::progress::Panel::Slips);
    assert_eq!(view.span, spell_core::progress::Span::Month);
    assert_eq!(p.slips[0].0.info().key, "unstressed_vowel");
    press(&mut app, KeyCode::Enter);
    assert!(app.progress.is_none(), "practice comes to the front");
    assert_eq!(
        app.practice.selection,
        Selection::Label("unstressed_vowel".into())
    );
    assert!(
        info(&app).starts_with("drilling unstressed vowel"),
        "{}",
        info(&app)
    );
    assert_eq!(
        app.shown().unwrap().card.headword,
        "separate",
        "my own slip first"
    );
}

#[test]
fn a_repeat_offender_opens_its_word_and_q_comes_back() {
    let mut app = app();
    two_misses(&app, "separate", "seperate", "unstressed_vowel");
    command(&mut app, "today");
    let p = &app.progress.as_ref().unwrap().1;
    assert_eq!(p.offenders[0].headword, "separate");
    type_text(&mut app, "h");
    assert_eq!(
        app.progress.as_ref().unwrap().0.panel,
        crate::tui::progress::Panel::Offenders,
        "h goes round from the words to the offenders"
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.status().view, "word");
    assert_eq!(app.word.as_ref().unwrap().headword, "separate");
    type_text(&mut app, "q");
    assert_eq!(app.status().view, "today", "back to the progress view");
}

#[test]
fn a_second_miss_nudges_me_to_write_a_mnemonic() {
    let mut app = app();
    // The seeded outline is already one miss in the error log.
    type_text(&mut app, "outlin");
    press(&mut app, KeyCode::Enter);
    assert!(
        info(&app).starts_with("outline: missed twice now · gm"),
        "{}",
        info(&app)
    );
}
