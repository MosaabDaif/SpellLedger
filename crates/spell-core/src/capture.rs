//! Capturing a word met while reading: `spell add`, `:add`.
//!
//! The word is saved with the sentence it came in, and with what the dictionary
//! (`lex.db`) says about it: part of speech, definition and American form,
//! copied into `words` so the ledger stands on its own. Without dictionary data the
//! word is still saved, with nothing but the sentence.
//!
//! Before saving, [`check`] says whether the word is an American spelling (then the
//! British one is saved instead: the CLI does so and says so, the TUI asks) or not in
//! the British word list at all (saved anyway, with a warning: a mistyped capture
//! would drill a misspelling).

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cloze;
use crate::lex::Lexicon;
use crate::options::Spelling;

/// What the dictionary says about a word before it's saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// The British spelling, when the word is an American one.
    pub british: Option<String>,
    /// In the British word list (or WordNet). `None` without dictionary data.
    pub known: Option<bool>,
}

pub fn check(lex: Option<&Lexicon>, word: &str, spelling: Spelling) -> Check {
    let Some(lex) = lex else {
        return Check::default();
    };
    // As it will be saved: trimmed, straight apostrophes (wouldn’t).
    let word = &tidy(word);
    let british = lex.british_form(word, spelling);
    let known = british.is_some()
        || lex.is_word(word, spelling)
        || lex.is_british_variant(word)
        || lex.sense(word).is_some();
    Check {
        british,
        known: Some(known),
    }
}

/// A word to save.
#[derive(Clone, Copy, Debug)]
pub struct Capture<'a> {
    pub word: &'a str,
    pub sentence: Option<&'a str>,
    pub source: Option<&'a str>,
}

/// What saving did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub word_id: i64,
    pub headword: String,
    /// A new word, rather than one already in the ledger (a built-in word, or an
    /// earlier capture: my sentence is added to its sentences).
    pub new: bool,
    /// Its part of speech and definition, when the dictionary has them.
    pub pos: Option<String>,
    pub definition: Option<String>,
    /// The sentence doesn't contain the word, so its card can't gap it.
    pub not_in_sentence: bool,
    /// It had been suspended or deleted, and capturing it brought it back.
    pub restored: bool,
    /// For a word that already had a sentence of mine: what became of this one.
    pub sentence_added: Option<Added>,
}

/// Saves a capture. `word` is saved as given: decide on the British form first.
pub fn save(
    conn: &mut Connection,
    lex: Option<&Lexicon>,
    capture: Capture,
    now: Timestamp,
) -> rusqlite::Result<Saved> {
    let headword = headword_for(conn, lex, &tidy(capture.word))?;
    let sentence = capture.sentence.map(tidy).filter(|s| !s.is_empty());
    let source = capture.source.map(tidy).filter(|s| !s.is_empty());
    // A gloss that doesn't give the word away on the Recall card. No syllables: the
    // patterns' guesses aren't good enough, so I write my own split with gs.
    let sense = lex.and_then(|l| l.sense_for_card(&headword));
    let us_form = lex.and_then(|l| l.us_form(&headword));

    let tx = conn.transaction()?;
    let existing: Option<(i64, bool, bool, Option<String>)> = tx
        .query_row(
            "SELECT w.id, w.deleted_at IS NOT NULL, COALESCE(c.suspended, 0),
                    w.captured_sentence
             FROM words w LEFT JOIN cards c ON c.word_id = w.id WHERE w.headword = ?1",
            [&headword],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let mut sentence_added = None;
    let (word_id, new, restored) = match existing {
        Some((id, deleted, suspended, first_sentence)) => {
            // Mine wins: fill only what's missing, and it counts as captured today.
            // The sentence becomes the first of mine if there's none yet; otherwise it
            // joins them (up to 3), never replacing one.
            tx.execute(
                "UPDATE words SET
                    pos        = COALESCE(pos, ?2),
                    definition = COALESCE(definition, ?3),
                    us_form    = COALESCE(us_form, ?4),
                    captured_sentence = COALESCE(captured_sentence, ?5),
                    captured_source   = CASE WHEN ?5 IS NULL THEN COALESCE(?6, captured_source)
                                             WHEN captured_sentence IS NULL THEN ?6
                                             ELSE captured_source END,
                    captured_at = ?7,
                    deleted_at  = NULL
                 WHERE id = ?1",
                params![
                    id,
                    sense.as_ref().map(|s| &s.pos),
                    sense.as_ref().map(|s| &s.definition),
                    us_form,
                    sentence,
                    source,
                    now.as_second()
                ],
            )?;
            tx.execute("UPDATE cards SET suspended = 0 WHERE word_id = ?1", [id])?;
            if first_sentence.is_some()
                && let Some(text) = &sentence
            {
                sentence_added = Some(add_sentence(&tx, id, text, source.as_deref(), now)?);
            }
            (id, false, deleted || suspended)
        }
        None => {
            tx.execute(
                "INSERT INTO words (headword, pos, definition, us_form, origin,
                                    captured_sentence, captured_source, captured_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'capture', ?5, ?6, ?7, ?7)",
                params![
                    headword,
                    sense.as_ref().map(|s| &s.pos),
                    sense.as_ref().map(|s| &s.definition),
                    us_form,
                    sentence,
                    source,
                    now.as_second()
                ],
            )?;
            (tx.last_insert_rowid(), true, false)
        }
    };
    tx.execute(
        "INSERT OR IGNORE INTO cards (word_id) VALUES (?1)",
        [word_id],
    )?;
    let (pos, definition): (Option<String>, Option<String>) = tx.query_row(
        "SELECT pos, definition FROM words WHERE id = ?1",
        [word_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.commit()?;
    Ok(Saved {
        word_id,
        not_in_sentence: sentence
            .as_deref()
            .is_some_and(|s| cloze::cloze(s, &headword).is_none()),
        headword,
        new,
        pos,
        definition,
        restored,
        sentence_added,
    })
}

/// How many of my own sentences a word keeps: the captured one and up to two more.
pub const MY_SENTENCES: usize = 3;

/// What became of a sentence for a word that already had one of mine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// One more of mine.
    Yes,
    /// The word already has [`MY_SENTENCES`] of mine: not added.
    Full,
    /// It's one I already gave.
    Already,
}

/// Adds one of my sentences to a word, never replacing one: the captured sentence
/// stays the first, the others follow in `my_sentences`.
pub fn add_sentence(
    conn: &Connection,
    word_id: i64,
    text: &str,
    source: Option<&str>,
    now: Timestamp,
) -> rusqlite::Result<Added> {
    let added = would_add(conn, word_id, text)?;
    if added == Added::Yes {
        conn.execute(
            "INSERT INTO my_sentences (word_id, text, source, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![word_id, text, source, now.as_second()],
        )?;
    }
    Ok(added)
}

/// What [`add_sentence`] would do, without doing it (the learning list says so first).
pub fn would_add(conn: &Connection, word_id: i64, text: &str) -> rusqlite::Result<Added> {
    let (first, mine): (Option<String>, Vec<String>) = (
        conn.query_row(
            "SELECT captured_sentence FROM words WHERE id = ?1",
            [word_id],
            |r| r.get(0),
        )?,
        conn.prepare("SELECT text FROM my_sentences WHERE word_id = ?1")?
            .query_map([word_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?,
    );
    if first.as_deref() == Some(text) || mine.iter().any(|m| m == text) {
        return Ok(Added::Already);
    }
    if usize::from(first.is_some()) + mine.len() >= MY_SENTENCES {
        return Ok(Added::Full);
    }
    Ok(Added::Yes)
}

/// My sentences for a word after the captured one, oldest first.
pub fn more_sentences(conn: &Connection, word_id: i64) -> rusqlite::Result<Vec<String>> {
    conn.prepare_cached(
        "SELECT text FROM my_sentences WHERE word_id = ?1 ORDER BY added_at, rowid",
    )?
    .query_map([word_id], |r| r.get(0))?
    .collect()
}

/// The headword to save: the word as I typed it, unless only its capital is new. A
/// word already in the ledger with a lower-case first letter (Separate for separate),
/// or one the dictionary knows only in lower case (Ephemeral at the start of a
/// sentence), is saved in lower case, so it never becomes a second card.
pub(crate) fn headword_for(
    conn: &Connection,
    lex: Option<&Lexicon>,
    word: &str,
) -> rusqlite::Result<String> {
    let lower = lower_first(word);
    if lower == word {
        return Ok(lower);
    }
    let exists = |w: &str| -> rusqlite::Result<bool> {
        conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM words WHERE headword = ?1)",
            [w],
            |r| r.get(0),
        )
    };
    if exists(word)? {
        return Ok(word.to_string());
    }
    if exists(&lower)? {
        return Ok(lower);
    }
    // Wednesday and London are in the list with their capital: they keep it.
    let capital_known = lex.is_some_and(|l| l.has_exact(word));
    let lower_known = lex.is_some_and(|l| l.has_exact(&lower) || l.sense(&lower).is_some());
    Ok(if lower_known && !capital_known {
        lower
    } else {
        word.to_string()
    })
}

fn lower_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The sentence with `from` respelt as `to`, as a whole word: when I typed `color`
/// and the British `colour` is saved, the sentence must hold `colour` for its card to
/// gap it. A capital at the start of the word is kept.
pub fn respell(sentence: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    // The word and its regular endings: color's, colors, colored → colour's …
    let from = from.to_lowercase();
    let ending = |word: &str| -> Option<String> {
        let lower = word.to_lowercase();
        let rest = lower.strip_prefix(&from)?;
        ["", "s", "es", "ed", "d", "ing", "'s"]
            .contains(&rest)
            .then(|| rest.to_string())
    };
    let flush = |word: &mut String, out: &mut String| {
        match ending(word) {
            Some(rest) if word.starts_with(char::is_uppercase) => {
                let mut chars = to.chars();
                out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
                out.push_str(chars.as_str());
                out.push_str(&rest);
            }
            Some(rest) => {
                out.push_str(to);
                out.push_str(&rest);
            }
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in sentence.chars() {
        if c.is_alphabetic() || c == '\'' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// One line, single spaces, curly apostrophes straightened.
fn tidy(text: &str) -> String {
    crate::grade::normalise(text)
}

/// One line of `spell add -`: `word<TAB>sentence<TAB>source`, the last two optional.
pub fn parse_batch_line(line: &str) -> Option<(String, Option<String>, Option<String>)> {
    let mut fields = line.split('\t').map(str::trim);
    let word = fields.next().filter(|w| !w.is_empty())?.to_string();
    let mut next = || fields.next().filter(|f| !f.is_empty()).map(str::to_string);
    let sentence = next();
    let source = next();
    Some((word, sentence, source))
}

/// `:add word | sentence | source`, the last two optional.
pub fn parse_add_args(args: &str) -> Option<(String, Option<String>, Option<String>)> {
    let mut fields = args.split('|').map(str::trim);
    let word = fields.next().filter(|w| !w.is_empty())?.to_string();
    let mut next = || fields.next().filter(|f| !f.is_empty()).map(str::to_string);
    let sentence = next();
    let source = next();
    Some((word, sentence, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use crate::lex::tests::fixture;

    fn now() -> Timestamp {
        "2026-10-14T09:00:00Z".parse().unwrap()
    }

    fn capture<'a>(word: &'a str, sentence: Option<&'a str>) -> Capture<'a> {
        Capture {
            word,
            sentence,
            source: Some("The Guardian"),
        }
    }

    #[test]
    fn a_new_word_copies_what_the_dictionary_says() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let sentence = Some("Fame is ephemeral.");
        let saved = save(
            ledger.conn_mut(),
            Some(&lex),
            capture("ephemeral", sentence),
            now(),
        )
        .unwrap();
        assert!(saved.new && !saved.not_in_sentence);
        assert_eq!(saved.pos.as_deref(), Some("adjective"));
        let row: (String, Option<String>, String, i64) = ledger
            .conn()
            .query_row(
                "SELECT origin, syllables, captured_source, captured_at FROM words WHERE id = ?1",
                [saved.word_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "capture".into(),
                None,
                "The Guardian".into(),
                now().as_second()
            )
        );
        let cards: i64 = ledger
            .conn()
            .query_row("SELECT count(*) FROM cards", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cards, 1, "and a card, so it joins practice");
    }

    #[test]
    fn the_gloss_never_gives_the_word_away() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let lucid = save(ledger.conn_mut(), Some(&lex), capture("lucid", None), now()).unwrap();
        assert_eq!(
            lucid.definition.as_deref(),
            Some("transparently clear; easily understandable"),
            "the first gloss says lucidly: the next one is used"
        );
        let nadir = save(ledger.conn_mut(), Some(&lex), capture("nadir", None), now()).unwrap();
        assert_eq!(
            nadir.definition.as_deref(),
            Some("the ____ point, opposite the zenith"),
            "no clean gloss: the word is gapped"
        );
    }

    #[test]
    fn without_dictionary_data_the_word_is_still_saved() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let saved = save(ledger.conn_mut(), None, capture("ephemeral", None), now()).unwrap();
        assert!(saved.new);
        assert_eq!(saved.definition, None);
    }

    #[test]
    fn capturing_a_known_word_keeps_mine_and_takes_the_new_sentence() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let first = save(
            ledger.conn_mut(),
            Some(&lex),
            capture("ephemeral", Some("old ephemeral")),
            now(),
        )
        .unwrap();
        ledger
            .conn()
            .execute_batch(
                "UPDATE words SET definition = 'mine', mnemonic = 'm';
                 UPDATE cards SET suspended = 1;",
            )
            .unwrap();
        let later = "2026-10-20T09:00:00Z".parse().unwrap();
        let again = save(
            ledger.conn_mut(),
            Some(&lex),
            capture("ephemeral", Some("Ephemeral joys.")),
            later,
        )
        .unwrap();
        assert_eq!(again.word_id, first.word_id);
        assert!(!again.new && again.restored, "suspended, now back");
        assert_eq!(
            again.definition.as_deref(),
            Some("mine"),
            "my definition stays"
        );
        let (sentence, at): (String, i64) = ledger
            .conn()
            .query_row(
                "SELECT captured_sentence, captured_at FROM words",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (sentence.as_str(), at),
            ("old ephemeral", later.as_second()),
            "the first sentence stays; it counts as captured today"
        );
        assert_eq!(again.sentence_added, Some(Added::Yes));
        assert_eq!(
            more_sentences(ledger.conn(), again.word_id).unwrap(),
            ["Ephemeral joys."]
        );
    }

    #[test]
    fn up_to_three_of_my_sentences_never_replacing_one() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let mut save_with = |s: &str| {
            save(
                ledger.conn_mut(),
                Some(&lex),
                capture("ephemeral", Some(s)),
                now(),
            )
            .unwrap()
            .sentence_added
        };
        assert_eq!(
            save_with("One ephemeral thing."),
            None,
            "the first is the captured one"
        );
        assert_eq!(save_with("Two ephemeral things."), Some(Added::Yes));
        assert_eq!(save_with("Three ephemeral things."), Some(Added::Yes));
        assert_eq!(save_with("Four ephemeral things."), Some(Added::Full));
        assert_eq!(save_with("Two ephemeral things."), Some(Added::Already));
        let card = crate::practice::card::load(ledger.conn(), 1)
            .unwrap()
            .unwrap();
        assert_eq!(
            card.captured_sentence.as_deref(),
            Some("One ephemeral thing.")
        );
        assert_eq!(
            card.my_sentences,
            ["Two ephemeral things.", "Three ephemeral things."]
        );
    }

    #[test]
    fn a_capital_never_makes_a_second_card() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        save(ledger.conn_mut(), None, capture("separate", None), now()).unwrap();
        let again = save(ledger.conn_mut(), None, capture("Separate", None), now()).unwrap();
        assert_eq!((again.headword.as_str(), again.new), ("separate", false));
        let first = save(
            ledger.conn_mut(),
            Some(&lex),
            capture("Ephemeral", None),
            now(),
        )
        .unwrap();
        assert_eq!(
            first.headword, "ephemeral",
            "the dictionary knows it in lower case"
        );
        let unknown = save(ledger.conn_mut(), Some(&lex), capture("Zyxt", None), now()).unwrap();
        assert_eq!(
            unknown.headword, "Zyxt",
            "nothing says otherwise: kept as typed"
        );
    }

    #[test]
    fn a_source_alone_still_counts() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        save(ledger.conn_mut(), None, capture("ephemeral", None), now()).unwrap();
        let only_source = Capture {
            word: "ephemeral",
            sentence: None,
            source: Some("The Times"),
        };
        save(ledger.conn_mut(), None, only_source, now()).unwrap();
        let source: String = ledger
            .conn()
            .query_row("SELECT captured_source FROM words", [], |r| r.get(0))
            .unwrap();
        assert_eq!(source, "The Times");
    }

    #[test]
    fn a_sentence_without_the_word_is_flagged() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let saved = save(
            ledger.conn_mut(),
            None,
            capture("ephemeral", Some("Nothing lasts.")),
            now(),
        )
        .unwrap();
        assert!(saved.not_in_sentence);
    }

    #[test]
    fn check_spots_american_and_unknown_words() {
        let (_dir, lex) = fixture();
        let us = check(Some(&lex), "color", Spelling::Ise);
        assert_eq!(us.british.as_deref(), Some("colour"));
        assert_eq!(
            check(Some(&lex), "ephemeral", Spelling::Ise).known,
            Some(true)
        );
        assert_eq!(
            check(Some(&lex), "ephemaral", Spelling::Ise).known,
            Some(false)
        );
        assert_eq!(check(None, "ephemaral", Spelling::Ise), Check::default());
        assert_eq!(
            check(Some(&lex), "spelled", Spelling::Ise).known,
            Some(true),
            "VarCon's equal British"
        );
        assert_eq!(
            check(Some(&lex), "  colour ", Spelling::Ise).known,
            Some(true),
            "tidied first"
        );
    }

    #[test]
    fn respell_turns_the_typed_word_british() {
        assert_eq!(
            respell("The color faded. Color!", "color", "colour"),
            "The colour faded. Colour!"
        );
        assert_eq!(
            respell("discolored", "color", "colour"),
            "discolored",
            "whole words only"
        );
    }

    #[test]
    fn batch_and_command_lines() {
        assert_eq!(
            parse_batch_line("ephemeral\tFame is ephemeral.\tThe Guardian"),
            Some((
                "ephemeral".into(),
                Some("Fame is ephemeral.".into()),
                Some("The Guardian".into())
            ))
        );
        assert_eq!(parse_batch_line("word"), Some(("word".into(), None, None)));
        assert_eq!(parse_batch_line("  \t x"), None);
        assert_eq!(
            parse_add_args("ephemeral | Fame is ephemeral. "),
            Some(("ephemeral".into(), Some("Fame is ephemeral.".into()), None))
        );
    }
}
