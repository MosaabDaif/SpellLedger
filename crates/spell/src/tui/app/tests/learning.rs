//! The learning list: `:learning`, checking, `z=`, `zg`, `:learn`.

use super::capture::app_with_lexicon;
use super::*;

fn info(app: &App) -> String {
    match &app.message {
        Some(Message::Info(text)) => text.clone(),
        other => panic!("not an info message: {other:?}"),
    }
}

fn kept(app: &App) -> String {
    app.ledger
        .meta("learning_list")
        .unwrap()
        .unwrap_or_default()
}

/// Opens the list and types `lines` into it, one per line, then Esc (which checks).
fn type_list(app: &mut App, lines: &[&str]) {
    command(app, "learning");
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            press(app, KeyCode::Enter);
        }
        type_text(app, line);
    }
    press(app, KeyCode::Esc);
}

#[test]
fn each_word_is_checked_when_i_leave_insert() {
    let dir = TempDir::new("learning-check");
    let mut app = app_with_lexicon(&dir);
    type_list(
        &mut app,
        &["ephemeral", "color | The color faded.", "recieve"],
    );
    let list = app.learning.as_ref().expect("the list is open");
    assert_eq!(list.entries.len(), 3);
    assert_eq!(app.status().view, "learning 3 words · 2 ready · 1 to fix");
    assert_eq!(list.entries[1].headword, "colour");
    assert!(!list.entries[2].ready());
    assert_eq!(
        kept(&app),
        "ephemeral\ncolor | The color faded.\nrecieve",
        "kept in the ledger at every check"
    );
}

#[test]
fn z_fixes_a_misspelling_and_logs_it_as_my_slip() {
    let dir = TempDir::new("learning-z");
    let mut app = app_with_lexicon(&dir);
    type_list(&mut app, &["ephemeral", "recieve"]);
    type_text(&mut app, "gg]s");
    assert_eq!(app.ed().cursor().line, 1);
    type_text(&mut app, "z=");
    assert_eq!(app.choice.as_ref().unwrap().items, ["receive"]);
    type_text(&mut app, "1");
    assert_eq!(app.ed().text(), "ephemeral\nreceive");
    assert!(
        app.learning
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .all(|e| e.ready())
    );
    let slips: i64 = app
        .ledger
        .conn()
        .query_row(
            "SELECT count(*) FROM attempts WHERE context = 'try' AND typed = 'recieve'
             AND target = 'receive' AND correct = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(slips, 1);
}

#[test]
fn zg_passes_a_name() {
    let dir = TempDir::new("learning-zg");
    let mut app = app_with_lexicon(&dir);
    type_list(&mut app, &["Kubernetes"]);
    assert!(!app.learning.as_ref().unwrap().entries[0].ready());
    type_text(&mut app, "zg");
    assert!(app.learning.as_ref().unwrap().entries[0].ready());
}

#[test]
fn learn_drills_learn_now_words_and_saves_the_rest() {
    let dir = TempDir::new("learning-learn");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "set learn_now=2");
    type_list(
        &mut app,
        &[
            "ephemeral | Fame is ephemeral.",
            "colour",
            "receive",
            "zzqx",
        ],
    );
    command(&mut app, "learn");
    assert!(app.learning.is_none(), "practice comes to the front");
    assert_eq!(
        info(&app),
        "learning 2 now · 1 saved for the coming days · 1 to fix in :learning"
    );
    let Selection::Words(ids) = &app.practice.selection else {
        panic!("a session of the learnt words");
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(app.shown().unwrap().card.headword, "ephemeral");
    assert_eq!(kept(&app), "zzqx", "the word still to fix stays");
    command(&mut app, "learning");
    assert_eq!(
        app.ed().text(),
        "zzqx\n",
        "and comes back, ready to add more"
    );
}

#[test]
fn a_word_already_mine_gains_a_sentence() {
    let dir = TempDir::new("learning-mine");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "add ephemeral | Fame is ephemeral.");
    type_list(&mut app, &["ephemeral | Youth is ephemeral."]);
    let entry = &app.learning.as_ref().unwrap().entries[0];
    assert!(
        entry
            .warnings
            .contains(&spell_core::learning::Warning::AlreadyYours(Some(
                spell_core::capture::Added::Yes
            )))
    );
    assert!(screen(&mut app, 100, 24).contains("already yours: sentence added"));
    command(&mut app, "learn");
    let card =
        spell_core::practice::card::load(app.ledger.conn(), app.shown().unwrap().card.word_id)
            .unwrap()
            .unwrap();
    assert_eq!(
        card.captured_sentence.as_deref(),
        Some("Fame is ephemeral.")
    );
    assert_eq!(card.my_sentences, ["Youth is ephemeral."]);
}

#[test]
fn q_keeps_the_list_and_q_bang_empties_it() {
    let dir = TempDir::new("learning-q");
    let mut app = app_with_lexicon(&dir);
    type_list(&mut app, &["ephemeral"]);
    command(&mut app, "q");
    assert!(app.learning.is_none());
    assert!(!app.should_quit(), ":q closes the list, not the app");
    assert_eq!(kept(&app), "ephemeral");
    command(&mut app, "learn");
    assert!(app.learning.is_some(), ":learn with no word opens the list");
    command(&mut app, "q!");
    assert_eq!(kept(&app), "");
}

#[test]
fn snapshot_learning() {
    let dir = TempDir::new("learning-snapshot");
    let mut app = app_with_lexicon(&dir);
    type_list(
        &mut app,
        &[
            "ephemeral",
            "color | The color faded quickly.",
            "recieve",
            "zzqx",
        ],
    );
    insta::assert_snapshot!("learning_wide", screen(&mut app, 100, 22));
    insta::assert_snapshot!("learning_narrow", screen(&mut app, 80, 24));
}

#[test]
fn practice_comes_to_the_front_and_the_list_is_kept() {
    let dir = TempDir::new("learning-practice");
    let mut app = app_with_lexicon(&dir);
    type_list(&mut app, &["ephemeral"]);
    command(&mut app, "practice");
    assert!(app.learning.is_none());
    assert_eq!(kept(&app), "ephemeral");
}
