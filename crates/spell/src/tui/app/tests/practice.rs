//! The practice flow, driven by keys as I'd press them.

use super::*;
use spell_core::practice::{Mode as CardMode, Unrated};
use spell_core::scheduler::Rating;

fn answer(app: &mut App, text: &str) {
    type_text(app, text);
    press(app, KeyCode::Enter);
}

/// The word on screen.
fn word(app: &App) -> String {
    app.shown().expect("a card on screen").card.headword.clone()
}

fn count(app: &App, sql: &str) -> i64 {
    app.ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Answers the card on screen right, whatever its kind, and goes on.
fn play_right(app: &mut App) {
    match &app.practice.screen {
        Screen::Look(_) => press(app, KeyCode::Enter),
        Screen::Answer(_) => {
            let word = word(app);
            answer(app, &word);
        }
        Screen::Result { .. } => press(app, KeyCode::Enter),
        _ => panic!("not a card"),
    }
}

#[test]
fn the_first_card_is_outline_in_recall_ready_to_type() {
    let app = app();
    assert!(matches!(&app.practice.screen, Screen::Answer(s) if s.mode == CardMode::Recall));
    assert_eq!(word(&app), "outline");
    assert_eq!(app.mode(), Mode::Insert);
    assert_eq!(
        app.status().position,
        Some((1, 20)),
        "a full session: outline and 19 new words"
    );
}

#[test]
fn a_right_answer_shows_the_result_then_enter_goes_on() {
    let mut app = app();
    answer(&mut app, "outline");
    let Screen::Result { outcome, .. } = &app.practice.screen else {
        panic!("a result screen")
    };
    assert_eq!(outcome.review.unwrap().rating, Rating::Good);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.cursor_shape(), None, "no box, no cursor");
    press(&mut app, KeyCode::Enter);
    assert!(
        matches!(app.practice.screen, Screen::Look(_)),
        "a new word, in Study"
    );
    assert_eq!(word(&app), "colour", "the first pack's first word");
    assert_eq!(app.status().position, Some((2, 20)));
}

#[test]
fn an_empty_enter_asks_for_a_guess() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.practice.screen, Screen::Answer(_)));
    assert_eq!(
        app.message,
        Some(Message::Info("type your best guess".into()))
    );
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE context = 'practice'"
        ),
        0
    );
}

#[test]
fn a_word_missed_twice_is_looked_at_then_retyped_from_memory() {
    // outline's seed is one miss; "out line" again makes two in a row.
    let mut app = app();
    answer(&mut app, "out line");
    let Screen::Retype {
        covered,
        looking,
        outcome,
        ..
    } = &app.practice.screen
    else {
        panic!("a retype")
    };
    assert!(*covered && *looking);
    assert_eq!(
        outcome.labels,
        vec![spell_core::labels::Label::WordBoundary]
    );
    assert_eq!(app.mode(), Mode::Normal, "looking: no box yet");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.mode(), Mode::Insert, "covered, and typing");
    answer(&mut app, "outlne");
    assert!(is_retype(&app), "a wrong retype stays");
    assert_eq!(app.editor.text(), "", "with an empty box");
    assert_eq!(
        app.message,
        Some(Message::Error("not quite: type it again".into()))
    );
    answer(&mut app, "outline");
    assert!(matches!(
        app.practice.screen,
        Screen::Result { retyped: true, .. }
    ));
    assert_eq!(
        count(&app, "SELECT count(*) FROM reviews"),
        1,
        "the retypes aren't reviews"
    );
    assert_eq!(
        count(&app, "SELECT count(*) FROM attempts WHERE graded = 0"),
        2
    );
}

#[test]
fn a_first_miss_shows_the_proof_with_the_box_open() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter); // colour, in Study
    press(&mut app, KeyCode::Enter); // cover it
    answer(&mut app, "color");
    let Screen::Retype {
        covered,
        looking,
        outcome,
        ..
    } = &app.practice.screen
    else {
        panic!("a retype")
    };
    assert!(!covered && !looking);
    assert_eq!(outcome.labels[0], spell_core::labels::Label::Americanism);
    assert_eq!(app.mode(), Mode::Insert);
}

#[test]
fn study_answers_are_not_rated_and_come_back_as_recall() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter); // cover
    assert!(matches!(&app.practice.screen, Screen::Answer(s) if s.mode == CardMode::Study));
    answer(&mut app, "colour");
    let Screen::Result { outcome, .. } = &app.practice.screen else {
        panic!("a result")
    };
    assert_eq!(outcome.unrated, Some(Unrated::Study));
    type_text(&mut app, "3");
    assert_eq!(
        app.message,
        Some(Message::Error("study answers aren't rated".into()))
    );
    // Play on until colour comes back: as Recall, and rated.
    press(&mut app, KeyCode::Enter);
    for _ in 0..30 {
        if word(&app) == "colour" {
            break;
        }
        play_right(&mut app);
    }
    assert!(matches!(&app.practice.screen, Screen::Answer(s) if s.mode == CardMode::Recall));
    answer(&mut app, "colour");
    let Screen::Result { outcome, .. } = &app.practice.screen else {
        panic!("a result")
    };
    assert_eq!(outcome.review.unwrap().rating, Rating::Good);
}

#[test]
fn one_to_four_change_the_rating_and_go_on() {
    let mut app = app();
    answer(&mut app, "outline");
    type_text(&mut app, "4");
    let Some(Message::Info(text)) = &app.message else {
        panic!("{:?}", app.message)
    };
    assert!(text.starts_with("rated Easy · next in "), "{text}");
    assert_eq!(count(&app, "SELECT rating FROM reviews"), 4);
    assert_eq!(word(&app), "colour", "and on to the next card");
}

#[test]
fn gm_writes_a_mnemonic_and_esc_cancels() {
    let mut app = app();
    answer(&mut app, "outline");
    type_text(&mut app, "gm");
    assert_eq!(app.mode(), Mode::Command);
    assert_eq!(prompt_text(&app), "");
    answer(&mut app, "out + line, one word");
    assert_eq!(app.message, Some(Message::Info("mnemonic saved".into())));
    assert_eq!(
        app.shown().unwrap().card.mnemonic.as_deref(),
        Some("out + line, one word")
    );
    type_text(&mut app, "gm");
    assert_eq!(
        prompt_text(&app),
        "out + line, one word",
        "the old one to edit"
    );
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        app.shown().unwrap().card.mnemonic.as_deref(),
        Some("out + line, one word"),
        "Esc cancels"
    );
}

#[test]
fn dd_suspends_and_u_undoes() {
    let mut app = app();
    answer(&mut app, "outline");
    type_text(&mut app, "dd");
    assert_eq!(
        count(
            &app,
            "SELECT suspended FROM cards WHERE word_id =
        (SELECT id FROM words WHERE headword = 'outline')"
        ),
        1
    );
    assert_eq!(
        app.message,
        Some(Message::Info("suspended outline · u to undo".into()))
    );
    type_text(&mut app, "u");
    assert_eq!(
        count(&app, "SELECT count(*) FROM cards WHERE suspended = 1"),
        0
    );
}

#[test]
fn k_hides_the_word_until_i_answer() {
    let mut app = app();
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "K");
    let popup: String = app
        .popup
        .as_ref()
        .expect("K opens the entry")
        .iter()
        .map(|l| l.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!popup.to_lowercase().contains("outline"), "{popup}");
    assert!(popup.contains("_______"), "{popup}");
    type_text(&mut app, "x");
    assert!(app.popup.is_none(), "any key closes it");
    assert_eq!(app.editor.text(), "", "and does nothing else");
    // After answering, the entry shows the word.
    press(&mut app, KeyCode::Char('A'));
    answer(&mut app, "outline");
    type_text(&mut app, "K");
    assert!(
        app.popup.as_ref().unwrap()[0]
            .to_string()
            .contains("out·line")
    );
}

#[test]
fn hints_reveal_letters_and_half_the_word_is_a_miss() {
    let mut app = app();
    type_text(&mut app, "ou");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " h");
    assert_eq!(
        hint(&app).as_deref(),
        Some("hint: out"),
        "one past what's right"
    );
    type_text(&mut app, " h");
    assert_eq!(
        hint(&app).as_deref(),
        Some("hint: out"),
        "the box hasn't moved on"
    );
    type_text(&mut app, "A");
    type_text(&mut app, "tl");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " h");
    assert_eq!(hint(&app).as_deref(), Some("hint: outli"));
    assert_eq!(
        app.message,
        Some(Message::Info(
            "that's half the word: this one will count as a miss".into()
        ))
    );
    type_text(&mut app, "A");
    answer(&mut app, "ine");
    let Screen::Result { outcome, .. } = &app.practice.screen else {
        panic!("a result")
    };
    assert!(outcome.gave_up);
    assert_eq!(outcome.review.unwrap().rating, Rating::Again);
}

#[test]
fn the_summary_comes_after_the_batch_and_enter_keeps_going() {
    let mut app = app();
    command(&mut app, "set session_size=2 new_per_day=1");
    command(&mut app, "practice");
    assert_eq!(app.status().position, Some((1, 2)));
    for _ in 0..20 {
        if matches!(app.practice.screen, Screen::Summary { .. }) {
            break;
        }
        play_right(&mut app);
    }
    let Screen::Summary { summary, .. } = &app.practice.screen else {
        panic!("a summary")
    };
    assert_eq!((summary.right_first_time, summary.recalled), (2, 2));
    assert_eq!(app.mode(), Mode::Normal);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.message,
        Some(Message::Info(
            "Nothing due · 2 more new words, beyond today's 1".into()
        ))
    );
    assert!(app.shown().is_some(), "never an empty screen");
    let word = app.shown().unwrap().card.headword.clone();
    assert!(
        !["outline", "colour"].contains(&word.as_str()),
        "new words, not the ones just done: {word}"
    );
}

#[test]
fn practice_takes_a_pack() {
    let mut app = app();
    command(&mut app, "practice ise-yse");
    assert_eq!(word(&app), "organise");
    command(&mut app, "practice nonsense");
    assert_eq!(
        app.message,
        Some(Message::Error(
            "no pack called nonsense (Tab lists them)".into()
        ))
    );
    type_text(&mut app, ":practice do");
    press(&mut app, KeyCode::Tab);
    assert_eq!(prompt_text(&app), "practice double-l");
}

#[test]
fn every_answer_is_saved_and_quitting_ends_the_session() {
    let mut app = app();
    answer(&mut app, "outline");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE context = 'practice'"
        ),
        1
    );
    command(&mut app, "q");
    assert!(app.should_quit());
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM sessions WHERE ended_at IS NOT NULL"
        ),
        1
    );
}

#[test]
fn snapshot_study() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

#[test]
fn snapshot_retype() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    answer(&mut app, "color");
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

#[test]
fn snapshot_retype_at_the_minimum_size() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    answer(&mut app, "color");
    insta::assert_snapshot!(screen(&mut app, MIN_WIDTH, MIN_HEIGHT));
}

#[test]
fn snapshot_result() {
    let mut app = app();
    answer(&mut app, "Outline");
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

#[test]
fn snapshot_summary() {
    let mut app = app();
    command(&mut app, "set session_size=2 new_per_day=1");
    command(&mut app, "practice");
    answer(&mut app, "outlin");
    press(&mut app, KeyCode::Enter);
    answer(&mut app, "outline");
    for _ in 0..20 {
        if matches!(app.practice.screen, Screen::Summary { .. }) {
            break;
        }
        play_right(&mut app);
    }
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

// Regressions from the M2 review.

#[test]
fn dd_then_u_keeps_the_study_words_recall() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter); // colour, in Study
    press(&mut app, KeyCode::Enter);
    answer(&mut app, "colour");
    type_text(&mut app, "dd");
    type_text(&mut app, "u");
    press(&mut app, KeyCode::Enter);
    for _ in 0..30 {
        if word(&app) == "colour" {
            break;
        }
        play_right(&mut app);
    }
    assert!(
        matches!(&app.practice.screen, Screen::Answer(s) if s.mode == CardMode::Recall),
        "colour still comes back for its graded Recall"
    );
}

#[test]
fn dd_twice_brings_the_word_back() {
    let mut app = app();
    answer(&mut app, "outline");
    type_text(&mut app, "dd");
    type_text(&mut app, "dd");
    assert_eq!(
        count(&app, "SELECT count(*) FROM cards WHERE suspended = 1"),
        0
    );
    assert_eq!(
        app.message,
        Some(Message::Info("outline is back in practice".into()))
    );
}

#[test]
fn n_on_a_study_word_does_nothing() {
    let mut app = app();
    answer(&mut app, "outline");
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "centre");
    assert!(
        matches!(app.practice.screen, Screen::Look(_)),
        "still looking"
    );
}

#[test]
fn k_stays_hidden_while_a_word_missed_twice_is_covered() {
    let mut app = app();
    answer(&mut app, "out line");
    press(&mut app, KeyCode::Enter); // cover
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "K");
    let popup = app.popup.as_ref().expect("K opens the entry");
    assert!(
        !popup.iter().any(|l| l.to_string().contains("line")),
        "{popup:?}"
    );
}

#[test]
fn a_hint_counts_letters_not_spaces() {
    let mut app = app();
    command(&mut app, "practice homophones");
    for _ in 0..40 {
        if word(&app) == "a lot"
            && matches!(&app.practice.screen, Screen::Answer(s) if s.mode == CardMode::Recall)
        {
            break;
        }
        play_right(&mut app);
    }
    assert_eq!(word(&app), "a lot");
    type_text(&mut app, "a");
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, " h");
    assert_eq!(
        hint(&app).as_deref(),
        Some("hint: a l"),
        "past the space to a letter"
    );
    assert_eq!(app.shown().unwrap().hint_letters(), 2);
}

#[test]
fn a_long_summary_keeps_its_footer_at_the_minimum_size() {
    let theme = Theme::new(spell_core::options::Theme::Terminal, true);
    let summary = spell_core::practice::Summary {
        right_first_time: 0,
        recalled: 10,
        to_watch: (0..10)
            .map(|i| (format!("w{i}"), Some("x".into())))
            .collect(),
    };
    let screen = Screen::Summary {
        summary,
        due_tomorrow: 3,
    };
    let view = screen.view(&theme, 54, 12);
    let text: Vec<String> = view.lines.iter().map(|l| l.to_string()).collect();
    assert_eq!(text.len(), 12, "{text:#?}");
    assert!(text[9].contains("… and 7 more"), "{text:#?}");
    assert!(text[11].starts_with("Enter: keep going"));
}

#[test]
fn learn_drills_the_word_now_beyond_new_per_day_then_the_day_goes_on() {
    let mut app = app();
    command(&mut app, "set new_per_day=0");
    command(
        &mut app,
        "learn serendipity | Finding it was pure serendipity.",
    );
    assert!(matches!(app.practice.selection, Selection::Words(_)));
    assert_eq!(word(&app), "serendipity");
    assert!(
        matches!(app.practice.screen, Screen::Look(_)),
        "Study first"
    );
    // Study, then its graded Recall: the word's first review.
    for _ in 0..6 {
        if matches!(app.practice.screen, Screen::Summary { .. }) {
            break;
        }
        play_right(&mut app);
    }
    assert!(matches!(app.practice.screen, Screen::Summary { .. }));
    let graded = count(
        &app,
        "SELECT count(*) FROM reviews r JOIN words w ON w.id = r.word_id
         WHERE w.headword = 'serendipity'",
    );
    assert_eq!(graded, 1);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.practice.selection, Selection::Daily);
    assert_eq!(word(&app), "outline", "the daily queue, due words first");
}
