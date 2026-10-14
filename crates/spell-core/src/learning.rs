//! The learning list: many words at once, each checked before I learn it.
//!
//! One word per line, as `:add` takes it (`word | my sentence | source`), or as
//! `spell add -` does (TAB between the parts). Blank lines and `#` lines are skipped.
//! Each line gets an [`Entry`]: the word as it will be saved, its definition, the
//! sentence its card will show first, and anything worth knowing.
//!
//! Only a misspelling stops a word being learnt: an American spelling becomes the
//! British one, and a word with no definition or sentence can still be learnt (with a
//! warning). A word the list doesn't know but my dictionary does (`zg`) is fine.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension};

use crate::capture::{self, Added, Capture};
use crate::cloze;
use crate::lex::{Lexicon, Sense};
use crate::options::Spelling;
use crate::practice::sentences;
use crate::suggest::suggest;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    /// I typed the American spelling: the British one will be learnt.
    American {
        typed: String,
    },
    /// Not in the British word list (nor my dictionary): fix it first.
    Misspelt {
        suggestions: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    NoDefinition,
    /// No sentence of mine, and none in the dictionary data.
    NoSentence,
    /// My sentence doesn't contain the word, so the card can't gap it.
    SentenceMissesWord,
    /// The same word on an earlier line.
    Duplicate,
    /// Already one of my words: what becomes of my sentence (`None`: I gave none).
    AlreadyYours(Option<Added>),
    /// No `lex.db`: nothing to check against.
    NoDictionary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The line in the list, from 0.
    pub line: usize,
    pub typed: String,
    /// As it will be saved: the British form, with its capital only if it needs one.
    pub headword: String,
    /// My sentence, respelt British if I typed the American word.
    pub sentence: Option<String>,
    pub source: Option<String>,
    pub status: Status,
    pub definition: Option<Sense>,
    /// The sentence the card will show first.
    pub shown: Option<String>,
    pub warnings: Vec<Warning>,
}

impl Entry {
    /// Can be learnt now: everything but a misspelling.
    pub fn ready(&self) -> bool {
        !matches!(self.status, Status::Misspelt { .. })
    }
}

/// Checks every line of `text`. `known` caches suggestions between checks: they scan
/// the whole word list, and most lines haven't changed.
pub fn check_list(
    conn: &Connection,
    text: &str,
    lex: Option<&Lexicon>,
    spelling: Spelling,
    mine: &HashSet<String>,
    known: &mut HashMap<String, Vec<String>>,
) -> rusqlite::Result<Vec<Entry>> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for (line, raw) in text.lines().enumerate() {
        let Some((word, sentence, source)) = parse(raw) else {
            continue;
        };
        let check = capture::check(lex, &word, spelling);
        let in_mine = mine.contains(&word.to_lowercase());
        let (status, british) = match (&check.british, check.known) {
            (Some(british), _) => (
                Status::American {
                    typed: word.clone(),
                },
                british.clone(),
            ),
            (None, Some(false)) if !in_mine => {
                let suggestions = known
                    .entry(word.to_lowercase())
                    .or_insert_with(|| {
                        lex.map(|l| suggest(l, &word, spelling, 3))
                            .unwrap_or_default()
                    })
                    .clone();
                (Status::Misspelt { suggestions }, word.clone())
            }
            _ => (Status::Ready, word.clone()),
        };
        let headword = capture::headword_for(conn, lex, &british)?;
        let sentence = match (&status, sentence) {
            (Status::American { typed }, Some(s)) => Some(capture::respell(&s, typed, &headword)),
            (_, s) => s,
        };
        let mut warnings = Vec::new();
        let definition = lex.and_then(|l| l.sense_for_card(&headword));
        match lex {
            None => warnings.push(Warning::NoDictionary),
            Some(_) if definition.is_none() && !matches!(status, Status::Misspelt { .. }) => {
                warnings.push(Warning::NoDefinition)
            }
            Some(_) => {}
        }
        if let Some(s) = &sentence
            && cloze::cloze(s, &headword).is_none()
        {
            warnings.push(Warning::SentenceMissesWord);
        }
        if !seen.insert(headword.to_lowercase()) {
            warnings.push(Warning::Duplicate);
        }
        let existing: Option<(i64, Option<String>)> = conn
            .query_row(
                "SELECT id, captured_sentence FROM words WHERE headword = ?1",
                [&headword],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let first_of_mine = match &existing {
            Some((id, first)) => {
                let added = match &sentence {
                    Some(s) => Some(capture::would_add(conn, *id, s)?),
                    None => None,
                };
                warnings.push(Warning::AlreadyYours(added));
                first.clone()
            }
            None => None,
        };
        let mine_first = first_of_mine.or_else(|| sentence.clone());
        let shown = sentences::preview(&headword, mine_first.as_deref(), lex);
        if shown.is_none() && lex.is_some() && !matches!(status, Status::Misspelt { .. }) {
            warnings.push(Warning::NoSentence);
        }
        entries.push(Entry {
            line,
            typed: word,
            headword,
            sentence,
            source,
            status,
            definition,
            shown,
            warnings,
        });
    }
    Ok(entries)
}

/// One line of the list: `word | sentence | source`, or TAB-separated. `None` for a
/// blank or `#` line.
fn parse(line: &str) -> Option<(String, Option<String>, Option<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    if line.contains('\t') {
        capture::parse_batch_line(line)
    } else {
        capture::parse_add_args(line)
    }
}

/// What learning the list did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Learnt {
    /// The words saved, in the list's order (the first `learn_now` are drilled now).
    pub word_ids: Vec<i64>,
    /// The lines still to fix, as I typed them: they stay in the list.
    pub leftover: String,
}

/// Saves every ready entry as a capture (a word already mine gains my sentence, never
/// losing one) and keeps the misspelt lines. `text` is the list the entries came from.
pub fn learn(
    conn: &mut Connection,
    lex: Option<&Lexicon>,
    text: &str,
    entries: &[Entry],
    now: Timestamp,
) -> rusqlite::Result<Learnt> {
    let lines: Vec<&str> = text.lines().collect();
    let mut learnt = Learnt::default();
    let mut leftover = Vec::new();
    for entry in entries {
        if !entry.ready() {
            leftover.push(lines.get(entry.line).copied().unwrap_or(&entry.typed));
            continue;
        }
        let capture = Capture {
            word: &entry.headword,
            sentence: entry.sentence.as_deref(),
            source: entry.source.as_deref(),
        };
        let saved = capture::save(conn, lex, capture, now)?;
        if !learnt.word_ids.contains(&saved.word_id) {
            learnt.word_ids.push(saved.word_id);
        }
    }
    learnt.leftover = leftover.join("\n");
    Ok(learnt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use crate::lex::tests::fixture;

    fn now() -> Timestamp {
        "2026-10-14T09:00:00Z".parse().unwrap()
    }

    fn check(ledger: &Ledger, lex: &Lexicon, text: &str) -> Vec<Entry> {
        check_list(
            ledger.conn(),
            text,
            Some(lex),
            Spelling::Ise,
            &HashSet::from(["zeitgeisty".to_string()]),
            &mut HashMap::new(),
        )
        .unwrap()
    }

    #[test]
    fn each_line_is_checked() {
        let (_dir, lex) = fixture();
        let ledger = Ledger::open_in_memory().unwrap();
        let text = "ephemeral\n\
                    color | The color faded. | a book\n\
                    # a comment\n\
                    \n\
                    recieve\n\
                    zeitgeisty | It was zeitgeisty.\n\
                    outline | Nothing here.\n\
                    ephemeral";
        let e = check(&ledger, &lex, text);
        assert_eq!(e.len(), 6, "comments and blank lines are skipped");

        assert_eq!(e[0].status, Status::Ready);
        assert!(e[0].definition.is_some());
        assert_eq!(
            e[0].shown.as_deref(),
            Some("The ephemeral joys of childhood never seem to last for long."),
            "the best sentence from the dictionary data"
        );

        assert_eq!(
            e[1].status,
            Status::American {
                typed: "color".into()
            }
        );
        assert_eq!(e[1].headword, "colour");
        assert_eq!(
            e[1].sentence.as_deref(),
            Some("The colour faded."),
            "respelt"
        );
        assert_eq!(e[1].source.as_deref(), Some("a book"));
        assert_eq!(
            e[1].shown.as_deref(),
            Some("The colour faded."),
            "mine first"
        );

        assert!(matches!(e[2].status, Status::Misspelt { .. }));
        assert!(!e[2].ready());
        assert_eq!(e[2].line, 4);

        assert_eq!(e[3].status, Status::Ready, "in my dictionary");
        assert!(e[3].warnings.contains(&Warning::NoDefinition));

        assert!(e[4].warnings.contains(&Warning::SentenceMissesWord));
        assert!(e[5].warnings.contains(&Warning::Duplicate));
    }

    #[test]
    fn a_word_already_mine_says_what_becomes_of_my_sentence() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let text = "ephemeral | Fame is ephemeral.";
        let entries = check(&ledger, &lex, text);
        learn(ledger.conn_mut(), Some(&lex), text, &entries, now()).unwrap();
        let again = check(&ledger, &lex, "ephemeral | Youth is ephemeral.");
        assert!(
            again[0]
                .warnings
                .contains(&Warning::AlreadyYours(Some(Added::Yes)))
        );
        let same = check(&ledger, &lex, "ephemeral | Fame is ephemeral.");
        assert!(
            same[0]
                .warnings
                .contains(&Warning::AlreadyYours(Some(Added::Already)))
        );
    }

    #[test]
    fn learning_saves_the_ready_words_and_keeps_the_rest() {
        let (_dir, lex) = fixture();
        let mut ledger = Ledger::open_in_memory().unwrap();
        let text = "recieve | I recieve mail.\nephemeral | Fame is ephemeral.\ncolor\nzzqx";
        let entries = check(&ledger, &lex, text);
        let learnt = learn(ledger.conn_mut(), Some(&lex), text, &entries, now()).unwrap();
        assert_eq!(learnt.word_ids.len(), 2);
        assert_eq!(
            learnt.leftover, "recieve | I recieve mail.\nzzqx",
            "as I typed them"
        );
        let headwords: Vec<String> = ledger
            .conn()
            .prepare("SELECT headword FROM words WHERE origin = 'capture' ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(headwords, ["ephemeral", "colour"]);
    }

    #[test]
    fn without_a_dictionary_everything_can_be_learnt() {
        let ledger = Ledger::open_in_memory().unwrap();
        let entries = check_list(
            ledger.conn(),
            "anything",
            None,
            Spelling::Ise,
            &HashSet::new(),
            &mut HashMap::new(),
        )
        .unwrap();
        assert!(entries[0].ready());
        assert_eq!(entries[0].warnings, [Warning::NoDictionary]);
    }
}
