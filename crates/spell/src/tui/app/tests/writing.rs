//! The writing editor: `:draft`, `:e`, `:w`, `:q`, the check keys, and `:try`.

use super::*;
use crate::editor::Pos;
use spell_core::lex::Lexicon;
use spell_core::lex::build::{self, Sources};

/// A tiny dictionary for checking: receive (with a definition), colour/color, the
/// lose/loose trap, and the other words the tests write.
fn lexicon(dir: &TempDir) -> Lexicon {
    let sources = Sources::in_dir(&dir.0);
    let write = |p: &std::path::Path, text: &str| std::fs::write(p, text).unwrap();
    let words = "I\nit\nthe\na\nis\nhere\nDear\nAnn\nreceive\nrelieve\ncolour\nlose\nloose\nscrew\nthis\n\
                 you\nsent\nand\nlong\nline\nthat\nwraps\nat\nedge\nof\ncolumn\nso\nwrapping\nshows\ncode\n";
    write(&sources.ise_words, words);
    write(&sources.ize_words, words);
    write(&sources.affix, "REP 1\nREP f ph\n");
    write(&sources.varcon, "A Cv: color / B C: colour\n");
    write(
        &sources.wordnet,
        r#"<LexicalResource><Lexicon id="x">
  <LexicalEntry id="e"><Lemma writtenForm="receive" partOfSpeech="v"/><Sense id="s" synset="y"/></LexicalEntry>
  <Synset id="y"><Definition>get something that is given or sent</Definition></Synset>
</Lexicon></LexicalResource>"#,
    );
    write(
        &sources.hyphenation,
        "UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n",
    );
    let out = dir.0.join("lex.db");
    build::build(&sources, &out, |_| {}).unwrap();
    Lexicon::open(&out).unwrap()
}

fn app_checking(dir: &TempDir) -> App {
    let mut app = app();
    app.lexicon = Some(lexicon(dir));
    app
}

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

fn text(app: &App) -> String {
    app.writing
        .as_ref()
        .expect("the writing editor")
        .editor
        .text()
}

fn count(app: &App, sql: &str) -> i64 {
    app.ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn a_draft_is_checked_fixed_logged_and_measured() {
    let dir = TempDir::new("draft");
    let mut app = app_checking(&dir);
    command(&mut app, "draft 15m 200w");
    assert_eq!(app.mode(), Mode::Insert, "a draft opens ready to type");
    assert!(
        app.status().view.starts_with("draft"),
        "{}",
        app.status().view
    );
    type_text(&mut app, "I recieve it");
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "the color");
    assert_eq!(
        text(&app),
        "I recieve it\nthe color",
        "Enter makes a new line"
    );

    command(&mut app, "check");
    assert!(
        info(&app).starts_with("2 flags · ]s next"),
        "{}",
        info(&app)
    );
    type_text(&mut app, "gg0]s");
    assert_eq!(app.ed().cursor(), Pos::new(0, 2));
    assert_eq!(
        info(&app),
        "recieve: not in the British word list · z= suggestions"
    );

    // z= replaces it and logs the miss; u takes the text back, the log stays.
    type_text(&mut app, "z=");
    assert_eq!(app.choice.as_ref().unwrap().items[0], "receive");
    type_text(&mut app, "1");
    assert_eq!(text(&app), "I receive it\nthe color");
    assert!(
        info(&app).starts_with("logged recieve → receive"),
        "{}",
        info(&app)
    );
    type_text(&mut app, "u");
    assert_eq!(text(&app), "I recieve it\nthe color");

    // zw logs it too: I type the right form. The day's review is already taken.
    type_text(&mut app, "zw");
    assert_eq!(prompt_text(&app), "");
    type_text(&mut app, "receive");
    press(&mut app, KeyCode::Enter);
    assert_eq!(text(&app), "I receive it\nthe color");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE context = 'write' AND typed = 'recieve'
             AND target = 'receive' AND writing_id IS NOT NULL"
        ),
        2
    );
    assert_eq!(
        count(&app, "SELECT count(*) FROM reviews WHERE rating = 1"),
        1
    );

    command(&mut app, "w");
    assert_eq!(info(&app), "draft saved in the ledger · 5 words");
    command(&mut app, "q");
    assert!(app.writing.is_none());
    assert_eq!(
        info(&app),
        "draft: 5 words, 1 error (20.0 per 100 words), 1 Americanism"
    );
    let (body, words, errors, americanisms): (String, i64, i64, i64) = app
        .ledger
        .conn()
        .query_row(
            "SELECT body, words, errors, americanisms FROM writings WHERE kind = 'write'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (body.as_str(), words, errors, americanisms),
        ("I receive it\nthe color", 5, 1, 1),
        "recieve was an error even after I fixed it; color is counted apart"
    );
}

#[test]
fn a_file_keeps_its_line_endings_and_is_never_stored() {
    let dir = TempDir::new("file");
    let mut app = app_checking(&dir);
    let path = dir.0.join("email.txt");
    std::fs::write(&path, "Dear Ann,\r\nI recieve it.\r\n").unwrap();
    command(&mut app, &format!("e {}", path.display()));
    assert_eq!(text(&app), "Dear Ann,\nI recieve it.");
    assert!(info(&app).starts_with("1 flag"), "{}", info(&app));
    assert_eq!(app.mode(), Mode::Normal, "a file opens in NORMAL");

    type_text(&mut app, "x");
    assert_eq!(app.status().view, "email.txt [+]");
    command(&mut app, "q");
    assert_eq!(
        error(&app),
        "E37: No write since last change (add ! to override)"
    );
    assert!(app.writing.is_some());
    command(&mut app, "wq");
    assert!(app.writing.is_none());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "ear Ann,\r\nI recieve it.\r\n"
    );
    let (body, hash, words, errors): (Option<String>, Option<String>, i64, i64) = app
        .ledger
        .conn()
        .query_row(
            "SELECT body, hash, words, errors FROM writings WHERE kind = 'check'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(body, None, "a checked text is never stored");
    assert!(hash.is_some());
    assert_eq!((words, errors), (5, 1), "words at the first pass");

    // The same text again isn't measured twice.
    std::fs::write(&path, "Dear Ann,\r\nI recieve it.\r\n").unwrap();
    command(&mut app, &format!("e {}", path.display()));
    assert_eq!(app.writing.as_ref().unwrap().writing_id, None);
    command(&mut app, "q");
    assert_eq!(count(&app, "SELECT count(*) FROM writings"), 1);
}

#[test]
fn zg_passes_a_word_and_a_trap_only_here() {
    let dir = TempDir::new("zg");
    let mut app = app_checking(&dir);
    app.open_text(None, "Kubernetes is loose here", false);
    assert!(info(&app).starts_with("2 flags"), "{}", info(&app));
    type_text(&mut app, "zg");
    assert_eq!(info(&app), "Kubernetes: added to my dictionary");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM user_dict WHERE word = 'kubernetes'"
        ),
        1
    );
    type_text(&mut app, "]s");
    assert_eq!(
        info(&app),
        "loose: often confused with lose · zw if it's wrong, zg if it's right"
    );
    type_text(&mut app, "zg");
    assert_eq!(info(&app), "loose: fine in this text");
    command(&mut app, "check");
    assert_eq!(info(&app), "no flags · 4 words");
    assert_eq!(
        count(&app, "SELECT count(*) FROM user_dict"),
        1,
        "loose isn't added"
    );
}

#[test]
fn zw_wants_a_real_word() {
    let dir = TempDir::new("zw");
    let mut app = app_checking(&dir);
    app.open_text(None, "I recieve it", false);
    type_text(&mut app, "w");
    type_text(&mut app, "zw");
    type_text(&mut app, "receeve");
    press(&mut app, KeyCode::Enter);
    assert_eq!(error(&app), "not in the British word list: receeve");
    assert_eq!(text(&app), "I recieve it", "nothing changed");
    // stdin has no file: :w needs one.
    command(&mut app, "w");
    assert_eq!(error(&app), "E32: No file name (:w <path>)");
}

#[test]
fn try_checks_one_word() {
    let dir = TempDir::new("try");
    let mut app = app_checking(&dir);
    command(&mut app, "try recieve");
    let choice = app.choice.as_ref().expect("a list");
    assert_eq!(choice.items, ["receive", "relieve"]);
    type_text(&mut app, "1");
    assert!(
        info(&app).starts_with("logged recieve → receive"),
        "{}",
        info(&app)
    );
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE context = 'try' AND correct = 0"
        ),
        1
    );

    command(&mut app, "try color");
    assert!(
        app.choice.as_ref().unwrap().items.is_empty(),
        "logged at once"
    );
    type_text(&mut app, "x");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE typed = 'color' AND target = 'colour'"
        ),
        1
    );

    command(&mut app, "try colour");
    type_text(&mut app, "x");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE context = 'try' AND correct = 1"
        ),
        1
    );

    command(&mut app, "try loose");
    assert_eq!(app.choice.as_ref().unwrap().items, ["lose"]);
    type_text(&mut app, "q");
    assert!(app.choice.is_none(), "any other key: I meant loose");
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE typed = 'loose' AND correct = 1"
        ),
        1,
        "a right try, no miss"
    );
}

#[test]
fn spell_check_quits_when_its_editor_closes() {
    let dir = TempDir::new("spell-check");
    let ledger = Ledger::open_in_memory().unwrap();
    let mut setup = setup(ledger, paths(), Config::default());
    setup.lexicon = Some(lexicon(&dir));
    setup.start = Start::Check {
        path: None,
        text: "I recieve it\n".into(),
    };
    let mut app = App::new(setup);
    assert!(app.writing.is_some());
    assert!(info(&app).starts_with("1 flag"), "{}", info(&app));
    command(&mut app, "q");
    assert!(app.should_quit());
}

#[test]
fn ctrl_c_keeps_a_changed_file_and_saves_a_draft() {
    let dir = TempDir::new("ctrl-c");
    let mut app = app_checking(&dir);
    app.open_text(None, "I recieve it", false);
    type_text(&mut app, "x");
    ctrl(&mut app, 'c');
    assert!(!app.should_quit());
    assert!(error(&app).starts_with("E37"));
    command(&mut app, "q!");
    assert!(app.writing.is_none(), ":q! drops the changes");

    command(&mut app, "draft");
    type_text(&mut app, "unsaved words");
    ctrl(&mut app, 'c');
    assert!(app.should_quit());
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM writings WHERE body = 'unsaved words'"
        ),
        1
    );
}

#[test]
fn visual_mode_shows_in_the_statusline() {
    let dir = TempDir::new("visual");
    let mut app = app_checking(&dir);
    app.open_text(None, "one two\nthree", false);
    type_text(&mut app, "v");
    assert_eq!(app.mode(), Mode::Visual);
    press(&mut app, KeyCode::Esc);
    type_text(&mut app, "V");
    assert_eq!(app.mode(), Mode::VisualLine);
    type_text(&mut app, "jd");
    assert_eq!(text(&app), "");
}

#[test]
fn snapshot_writing() {
    let dir = TempDir::new("snapshot");
    let mut app = app_checking(&dir);
    app.open_text(
        None,
        "Dear Ann,\n\nI recieve the color you sent, and this is loose here: a long line \
         that wraps at the edge of the column so the wrapping shows.\n\n`cargo bild` is code.",
        false,
    );
    insta::assert_snapshot!(screen(&mut app, 80, 20));
}

#[test]
fn flags_are_underlined_in_normal_and_hidden_while_typing() {
    use ratatui::style::Modifier;
    let dir = TempDir::new("underline");
    let mut app = app_checking(&dir);
    app.open_text(None, "I recieve it", false);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
    let underlined = |terminal: &Terminal<TestBackend>| {
        // "I recieve it" starts at column 4 of row 1; the r of recieve is column 6.
        terminal.backend().buffer()[(6, 1)]
            .modifier
            .contains(Modifier::UNDERLINED)
    };
    terminal.draw(|f| app.draw(f)).unwrap();
    assert!(underlined(&terminal));
    assert!(
        !terminal.backend().buffer()[(4, 1)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    type_text(&mut app, "A");
    terminal.draw(|f| app.draw(f)).unwrap();
    assert!(!underlined(&terminal), "hidden in INSERT");
}

// Regressions from the M4 review.

#[test]
fn w_to_another_file_that_exists_needs_a_bang() {
    let dir = TempDir::new("e13");
    let mut app = app_checking(&dir);
    let other = dir.0.join("other.txt");
    std::fs::write(&other, "keep me\n").unwrap();
    app.open_text(None, "I recieve it", false);
    command(&mut app, &format!("w {}", other.display()));
    assert!(
        error(&app).starts_with("E13: File exists"),
        "{}",
        error(&app)
    );
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "keep me\n");
    command(&mut app, &format!("w! {}", other.display()));
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "I recieve it");
}

#[test]
fn a_new_file_ends_with_a_newline() {
    let dir = TempDir::new("newfile");
    let mut app = app_checking(&dir);
    let path = dir.0.join("new.txt");
    command(&mut app, &format!("e {}", path.display()));
    type_text(&mut app, "ihere is it");
    command(&mut app, "wq");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "here is it\n");
    let (words, hash): (i64, Option<String>) = app
        .ledger
        .conn()
        .query_row("SELECT words, hash FROM writings", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        (words, hash),
        (3, None),
        "an empty start: measured at the end, no hash"
    );
}

#[test]
fn a_trap_try_i_meant_is_a_right_try_and_try_stays_on_screen() {
    let dir = TempDir::new("trap-try");
    let mut app = app_checking(&dir);
    command(&mut app, "try loose");
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM attempts WHERE typed = 'loose' AND correct = 1"
        ),
        1
    );
    assert_eq!(
        app.farewell(),
        None,
        ":try in the app says nothing to the shell"
    );
}

#[test]
fn zw_without_a_dictionary_wants_one_of_my_words() {
    let mut app = app();
    app.open_text(None, "I recieve it", false);
    type_text(&mut app, "wzw");
    type_text(&mut app, "receeve");
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        error(&app),
        "no dictionary data, and not one of my words: receeve"
    );
    type_text(&mut app, "zw");
    type_text(&mut app, "separate");
    press(&mut app, KeyCode::Enter);
    assert!(
        info(&app).starts_with("logged recieve → separate"),
        "a built-in word"
    );
}

#[test]
fn spell_check_of_a_text_already_measured_still_says_its_counts() {
    let dir = TempDir::new("measured");
    let mut app = app_checking(&dir);
    app.open_text(None, "I recieve it", false);
    command(&mut app, "q");
    app.open_text(None, "I recieve it", true);
    command(&mut app, "q");
    assert!(app.should_quit());
    assert_eq!(
        app.farewell(),
        Some(
            "stdin: 3 words, 1 error (33.3 per 100 words) · already measured, so not counted again"
        )
    );
}

#[test]
fn a_text_checked_fixed_saved_and_checked_again_is_measured_once() {
    let dir = TempDir::new("end-hash");
    let mut app = app_checking(&dir);
    let path = dir.0.join("note.txt");
    std::fs::write(&path, "I recieve the color\n").unwrap();
    command(&mut app, &format!("e {}", path.display()));
    type_text(&mut app, "]sz=1");
    command(&mut app, "wq");
    assert_eq!(
        info(&app),
        "note.txt: 4 words, 1 error (25.0 per 100 words), 1 Americanism"
    );
    // The fixed text, checked again: already measured.
    command(&mut app, &format!("e {}", path.display()));
    assert_eq!(app.writing.as_ref().unwrap().writing_id, None);
    command(&mut app, "q");
    let (rows, errors, americanisms): (i64, i64, i64) = app
        .ledger
        .conn()
        .query_row(
            "SELECT count(*), sum(errors), sum(americanisms) FROM writings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((rows, errors, americanisms), (1, 1, 1));
}
