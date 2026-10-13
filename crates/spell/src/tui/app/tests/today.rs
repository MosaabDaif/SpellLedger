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
