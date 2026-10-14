//! `:add`, `:practice new`, and the `:words` list with its word view.

use super::*;
use spell_core::lex::Lexicon;
use spell_core::lex::build::{self, Sources};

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

/// A tiny dictionary: colour/color, ephemeral with a definition and two sentences.
fn lexicon(dir: &TempDir) -> Lexicon {
    let sources = Sources::in_dir(&dir.0);
    let write = |p: &std::path::Path, text: &str| std::fs::write(p, text).unwrap();
    write(&sources.ise_words, "colour\nephemeral\n");
    write(&sources.ize_words, "colour\nephemeral\n");
    write(&sources.affix, "REP 1\nREP f ph\n");
    write(&sources.varcon, "A Cv: color / B C: colour\n");
    write(
        &sources.wordnet,
        r#"<LexicalResource><Lexicon id="x">
  <LexicalEntry id="e"><Lemma writtenForm="ephemeral" partOfSpeech="s"/><Sense id="s" synset="y"/></LexicalEntry>
  <LexicalEntry id="c"><Lemma writtenForm="colour" partOfSpeech="n"/><Sense id="t" synset="z"/></LexicalEntry>
  <Synset id="y"><Definition>lasting a very short time</Definition></Synset>
  <Synset id="z"><Definition>a visual attribute of things</Definition></Synset>
</Lexicon></LexicalResource>"#,
    );
    write(
        &sources.tatoeba,
        "The ephemeral joys of childhood never seem to last for long.\nSome insects lead an ephemeral life of only a single day.\n",
    );
    write(
        &sources.hyphenation,
        "UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n1em\nem1er\n",
    );
    let out = dir.0.join("lex.db");
    build::build(&sources, &out, |_| {}).unwrap();
    Lexicon::open(&out).unwrap()
}

fn app_with_lexicon(dir: &TempDir) -> App {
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

#[test]
fn add_saves_with_the_definition_and_says_so() {
    let dir = TempDir::new("add");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "add ephemeral | Fame is ephemeral. | a novel");
    assert_eq!(
        info(&app),
        "saved ephemeral · adjective: lasting a very short time · :practice new to study it"
    );
    assert!(
        matches!(app.practice.screen, Screen::Answer(_)),
        "practice carries on underneath"
    );
}

#[test]
fn add_without_dictionary_data_still_saves() {
    let mut app = app();
    command(&mut app, "add ephemeral");
    assert_eq!(
        info(&app),
        "saved ephemeral · no dictionary data, so no definition yet · :practice new to study it"
    );
}

#[test]
fn add_asks_before_saving_an_american_spelling() {
    let dir = TempDir::new("ask");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "add color | The color faded.");
    assert_eq!(
        info(&app),
        "color is the US spelling: save colour instead? y/n"
    );
    type_text(&mut app, "y");
    assert!(info(&app).starts_with("updated colour"), "{}", info(&app));
    // n keeps what I typed; anything else cancels.
    command(&mut app, "add color");
    type_text(&mut app, "n");
    assert!(info(&app).starts_with("saved color"), "{}", info(&app));
    command(&mut app, "add color");
    press(&mut app, KeyCode::Esc);
    assert_eq!(info(&app), "not saved");
}

#[test]
fn add_warns_about_a_word_not_in_the_list() {
    let dir = TempDir::new("unknown");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "add ephemaral | It was ephemeral.");
    assert_eq!(
        info(&app),
        "saved ephemaral · not in the British word list: check the spelling · \
         word not found in the sentence · :practice new to study it"
    );
}

#[test]
fn practice_new_drills_todays_captures() {
    let mut app = app();
    command(&mut app, "practice new");
    assert_eq!(info(&app), "No captures today · :add <word>");
    assert_eq!(
        app.shown().unwrap().card.headword,
        "outline",
        "practice stays as it was"
    );
    command(&mut app, "add ephemeral | Fame is ephemeral.");
    command(&mut app, "practice new");
    assert_eq!(info(&app), "practising today's captures");
    let shown = app.shown().unwrap();
    assert_eq!(shown.card.headword, "ephemeral");
    assert!(
        matches!(app.practice.screen, Screen::Look(_)),
        "a new word starts in Study"
    );
    assert_eq!(
        shown.sentence(),
        Some("Fame is ephemeral."),
        "my own sentence"
    );
}

#[test]
fn the_words_list_moves_opens_and_closes() {
    let mut app = app();
    command(&mut app, "words");
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.status().view, "words");
    let total = app.words.as_ref().unwrap().rows.len();
    assert_eq!(app.status().position, Some((1, total)));
    type_text(&mut app, "jjk");
    assert_eq!(app.status().position, Some((2, total)));
    type_text(&mut app, "G");
    assert_eq!(app.status().position, Some((total, total)));
    type_text(&mut app, "gg");
    assert_eq!(app.status().position, Some((1, total)));
    type_text(&mut app, "/outl");
    press(&mut app, KeyCode::Enter);
    let selected = app
        .words
        .as_ref()
        .unwrap()
        .selected_row()
        .unwrap()
        .headword
        .clone();
    assert_eq!(selected, "outline");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.status().view, "word");
    assert_eq!(
        app.word.as_ref().unwrap().last_wrong.as_deref(),
        Some("out line")
    );
    type_text(&mut app, "q");
    assert_eq!(app.status().view, "words", "q goes back to the list");
    press(&mut app, KeyCode::Esc);
    assert!(app.words.is_some(), "the first Esc clears the search");
    press(&mut app, KeyCode::Esc);
    assert!(app.words.is_none(), "the second closes the list");
    assert_eq!(
        app.mode(),
        Mode::Normal,
        "back to the card as I left it (Esc before :words)"
    );
}

#[test]
fn dd_in_the_list_toggles_and_u_brings_back() {
    let mut app = app();
    command(&mut app, "words");
    let word = app
        .words
        .as_ref()
        .unwrap()
        .selected_row()
        .unwrap()
        .headword
        .clone();
    type_text(&mut app, "dd");
    assert_eq!(info(&app), format!("suspended {word} · u to undo"));
    assert!(
        app.words
            .as_ref()
            .unwrap()
            .selected_row()
            .unwrap()
            .suspended
    );
    type_text(&mut app, "u");
    assert_eq!(info(&app), format!("{word} is back in practice"));
    assert!(
        !app.words
            .as_ref()
            .unwrap()
            .selected_row()
            .unwrap()
            .suspended
    );
}

#[test]
fn gm_in_the_word_view_saves_the_mnemonic() {
    let mut app = app();
    command(&mut app, "words");
    type_text(&mut app, "/outl");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "gm");
    type_text(&mut app, "one word");
    press(&mut app, KeyCode::Enter);
    assert_eq!(info(&app), "mnemonic saved");
    assert_eq!(
        app.word.as_ref().unwrap().mnemonic.as_deref(),
        Some("one word")
    );
    // The practice card on screen is the same word: it shows it too.
    assert_eq!(
        app.shown().unwrap().card.mnemonic.as_deref(),
        Some("one word")
    );
}

#[test]
fn o_in_the_list_opens_add() {
    let mut app = app();
    command(&mut app, "words");
    type_text(&mut app, "o");
    assert_eq!(prompt_text(&app), "add ");
}

#[test]
fn snapshot_words_list() {
    let mut app = app();
    command(&mut app, "words");
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

#[test]
fn snapshot_word_view() {
    let mut app = app();
    command(&mut app, "words");
    type_text(&mut app, "/outl");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    insta::assert_snapshot!(screen(&mut app, 80, 24));
}

// Regressions from the M3 review.

#[test]
fn q_closes_the_word_then_the_list_before_quitting() {
    let mut app = app();
    command(&mut app, "words");
    press(&mut app, KeyCode::Enter);
    // Typed straight in: command() would press Esc first, which closes the word itself.
    let quit = |app: &mut App| {
        type_text(app, ":q");
        press(app, KeyCode::Enter);
    };
    quit(&mut app);
    assert!(app.word.is_none() && app.words.is_some(), "the word first");
    quit(&mut app);
    assert!(app.words.is_none() && !app.should_quit(), "then the list");
    quit(&mut app);
    assert!(app.should_quit());
}

#[test]
fn practice_from_the_list_comes_to_the_front() {
    let mut app = app();
    command(&mut app, "words");
    command(&mut app, "practice our-re");
    assert!(app.words.is_none(), "the list closes");
    assert_eq!(app.status().view, "practice");
}

#[test]
fn gs_writes_my_own_split_for_a_captured_word_only() {
    let mut app = app();
    command(&mut app, "add ephemeral");
    command(&mut app, "words");
    type_text(&mut app, "/ephem");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "gs");
    assert_eq!(
        prompt_text(&app),
        "ephemeral",
        "no dictionary data: the word itself"
    );
    ctrl(&mut app, 'u');
    type_text(&mut app, "e-phem-er-al");
    press(&mut app, KeyCode::Enter);
    assert_eq!(info(&app), "syllables saved: e·phem·er·al");
    assert_eq!(
        app.word.as_ref().unwrap().syllables.as_deref(),
        Some("e·phem·er·al")
    );
    // A built-in word keeps its pack's split.
    type_text(&mut app, "q");
    type_text(&mut app, "/outl");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "gs");
    assert_eq!(
        app.message,
        Some(Message::Error(
            "built-in words keep their hand-written split".into()
        ))
    );
}

#[test]
fn gx_hides_the_sentence_for_good_and_shows_the_next() {
    let dir = TempDir::new("gx");
    let mut app = app_with_lexicon(&dir);
    command(&mut app, "add ephemeral | Fame is ephemeral.");
    command(&mut app, "practice new");
    let shown = app.shown().unwrap();
    assert_eq!(shown.sentences.len(), 3, "mine, then two from Tatoeba");
    assert_eq!(shown.sentence(), Some("Fame is ephemeral."), "mine first");

    type_text(&mut app, "gx");
    assert_eq!(info(&app), "sentence hidden · here's the next");
    let shown = app.shown().unwrap();
    let next = shown.sentence().unwrap().to_string();
    assert!(
        next.contains("ephemeral") && next != "Fame is ephemeral.",
        "{next}"
    );
    assert_eq!(shown.sentences.len(), 2);

    // Gone for good: the card comes back without it.
    command(&mut app, "practice new");
    let shown = app.shown().unwrap();
    assert_eq!(shown.sentence(), Some(next.as_str()));
    assert!(!shown.sentences.iter().any(|s| s == "Fame is ephemeral."));
}
