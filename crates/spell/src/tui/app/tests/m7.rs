//! M7: the speak keys, Listen cards, and `:listen`. Speech is a recording speaker
//! here: nothing is ever heard, and each utterance's texts are kept.

use std::sync::{Arc, Mutex};

use super::*;
use crate::speech::Speaker;
use spell_core::practice::{Mode as CardMode, card};

type Said = Arc<Mutex<Vec<Vec<String>>>>;

/// An app on a seeded ledger, `prepare`d first, with speech that's recorded (or none).
fn app_speaking(speech: bool, prepare: impl FnOnce(&Ledger)) -> (App, Said) {
    let mut ledger = Ledger::open_in_memory().unwrap();
    let calendar = Calendar::new(TimeZone::UTC, spell_core::day::DEFAULT_DAY_STARTS);
    spell_core::seed::seed(ledger.conn_mut(), Timestamp::now(), &calendar).unwrap();
    prepare(&ledger);
    let said: Said = Arc::new(Mutex::new(Vec::new()));
    let mut setup = setup(ledger, paths(), Config::default());
    if speech {
        setup.speaker = Speaker::recording(Arc::clone(&said));
    }
    let mut app = App::new(setup);
    app.history_file = None;
    (app, said)
}

/// "outline" (due first) made stable: answered right last, stability past 21 days.
fn stable_outline(ledger: &Ledger) {
    ledger
        .conn()
        .execute_batch(
            "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
             SELECT id, 'outline', 'outline', 1, 1, 'practice', 4102444800, '2000-01-01'
             FROM words WHERE headword = 'outline';
             UPDATE cards SET stability = 30, difficulty = 5, last_review_day = '2000-01-01'
             WHERE word_id = (SELECT id FROM words WHERE headword = 'outline');",
        )
        .unwrap();
}

fn info(app: &App) -> String {
    match &app.message {
        Some(Message::Info(text)) => text.clone(),
        other => panic!("not an info message: {other:?}"),
    }
}

fn last_said(said: &Said) -> Vec<String> {
    said.lock().unwrap().last().cloned().unwrap_or_default()
}

#[test]
fn a_stable_card_is_a_listen_card_that_says_the_word_then_the_sentence() {
    let (mut app, said) = app_speaking(true, stable_outline);
    let shown = app.shown().expect("a card").clone();
    assert_eq!(shown.card.headword, "outline");
    assert_eq!(shown.mode, CardMode::Listen);
    let spoken = last_said(&said);
    assert_eq!(spoken[0], "outline");
    assert!(
        spoken[1].contains("outline"),
        "the sentence, word and all: {spoken:?}"
    );
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("listen · type the word you hear"), "{text}");
    assert!(
        !text.contains("a general plan"),
        "no definition on a Listen card: {text}"
    );

    // A miss drops it back to Recall.
    type_text(&mut app, "outlyne");
    press(&mut app, KeyCode::Enter);
    assert!(is_retype(&app));
    let mode: String = app
        .ledger
        .conn()
        .query_row(
            "SELECT mode FROM reviews ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(mode, "listen");
    let id = shown.card.word_id;
    assert_eq!(
        card::mode_of(app.ledger.conn(), id, Some(21)).unwrap(),
        CardMode::Recall
    );
}

#[test]
fn without_speech_the_same_card_is_recall() {
    let (app, _) = app_speaking(false, stable_outline);
    assert_eq!(app.shown().unwrap().mode, CardMode::Recall);
}

#[test]
fn the_speak_keys_say_the_word_and_the_sentence() {
    let (mut app, said) = app_speaking(true, |_| {});
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " l");
    assert_eq!(last_said(&said), ["outline"]);
    type_text(&mut app, " s");
    let sentence = last_said(&said);
    assert_eq!(sentence.len(), 1);
    assert!(
        sentence[0].contains("outline"),
        "the gap filled: {sentence:?}"
    );
}

#[test]
fn listen_dictates_scores_and_logs_a_word() {
    let (mut app, said) = app_speaking(true, |ledger| {
        ledger
            .conn()
            .execute(
                "UPDATE words SET captured_sentence = 'I received the parcel.', captured_at = 1
                 WHERE headword = 'colour'",
                [],
            )
            .unwrap();
    });
    command(&mut app, "listen");
    assert_eq!(last_said(&said), ["I received the parcel."], "mine first");
    assert_eq!(
        app.status().position,
        Some((1, app.listen.as_ref().unwrap().sentences.len()))
    );
    type_text(&mut app, "i recieved the parcel");
    press(&mut app, KeyCode::Enter);
    let score = app.listen.as_ref().unwrap().result.clone().expect("scored");
    assert_eq!((score.right(), score.total()), (3, 4));
    let today = app.calendar().day_of(Timestamp::now());
    assert_eq!(
        spell_core::dictation::totals(app.ledger.conn(), today, today).unwrap(),
        (4, 3)
    );
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("received (you wrote recieved)"), "{text}");

    // Space replays; + is faster.
    type_text(&mut app, " ");
    assert_eq!(said.lock().unwrap().len(), 2);
    type_text(&mut app, "+");
    assert_eq!(app.speed, 110);

    type_text(&mut app, "zw");
    assert!(info(&app).contains("recieved"), "{}", info(&app));
    let context: String = app
        .ledger
        .conn()
        .query_row(
            "SELECT context FROM attempts WHERE typed = 'recieved'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(context, "listen");

    press(&mut app, KeyCode::Enter);
    assert!(
        app.listen.as_ref().unwrap().result.is_none(),
        "the next sentence"
    );
    assert_eq!(
        app.ledger.meta("listen_next").unwrap().as_deref(),
        Some("1")
    );
    command(&mut app, "q");
    assert!(app.listen.is_none());
}

#[test]
fn listen_reads_a_file_without_keeping_its_place() {
    let dir = TempDir::new("listen");
    let path = dir.0.join("letter.txt");
    std::fs::write(&path, "Dear Ann. Thanks for the parcel!").unwrap();
    let (mut app, said) = app_speaking(true, |_| {});
    command(&mut app, &format!("listen {}", path.display()));
    let view = app.listen.as_ref().unwrap();
    assert!(view.private);
    assert_eq!(view.sentences, ["Dear Ann.", "Thanks for the parcel!"]);
    assert_eq!(last_said(&said), ["Dear Ann."]);
    type_text(&mut app, "Dear Ann");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(last_said(&said), ["Thanks for the parcel!"]);
    assert_eq!(app.ledger.meta("listen_next").unwrap(), None);
}

#[test]
fn without_speech_listen_explains_and_the_plan_skips_it() {
    let (mut app, _) = app_speaking(false, |_| {});
    command(&mut app, "listen");
    assert!(app.listen.is_none());
    assert!(matches!(&app.message, Some(Message::Error(e)) if e.contains("espeak-ng")));
    command(&mut app, "plan start");
    type_text(&mut app, "jj");
    press(&mut app, KeyCode::Enter);
    assert!(info(&app).starts_with("skipped: no text-to-speech"));
    let text = screen(&mut app, 80, 24);
    assert!(text.contains("skipped: no text-to-speech"), "{text}");
}

#[test]
fn the_test_stays_silent() {
    let (mut app, said) = app_speaking(true, stable_outline);
    let before = said.lock().unwrap().len();
    command(&mut app, "test");
    type_text(&mut app, "anything");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " l");
    assert_eq!(
        said.lock().unwrap().len(),
        before,
        "no audio during the test"
    );
}
