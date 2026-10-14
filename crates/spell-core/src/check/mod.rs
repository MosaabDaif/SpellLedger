//! The check pass: `:check` in the writing editor, and `spell check`.
//!
//! Each prose word (see [`prose`]) gets one of four answers:
//! - **not a word**: in neither the British word list for the `spelling` option nor
//!   my personal dictionary. An error.
//! - **Americanism**: an American spelling where British English has a clear
//!   preference (color, center, -ize under `spelling = "ise"`). Flagged, with the
//!   British form.
//! - **British variant**: both forms are British (learnt and learned, spelt and
//!   spelled), or VarCon calls it a common British variant (focussed). Fine: not flagged.
//! - **trap**: a real word that's a known homophone or one-word/two-word slip
//!   ([`homophones::CHECK_TRAPS`]), for me to confirm.
//!
//! The pass only reads: logging (`zw`) and the personal dictionary (`zg`) are the
//! editor's business.

pub mod prose;

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};

use crate::homophones;
use crate::lex::Lexicon;
use crate::options::Spelling;

/// What's wrong with a flagged word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    NotAWord,
    /// The British spelling, as the word list writes it (the editor matches the
    /// capital of the word it replaces).
    American {
        british: String,
    },
    /// The words it's often mistaken for.
    Trap {
        alternatives: Vec<&'static str>,
    },
}

/// A flagged word, where it is (character columns), and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flag {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub word: String,
    pub kind: Kind,
}

/// What one pass found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// Prose words: the denominator of errors per 100 words.
    pub words: usize,
    pub flags: Vec<Flag>,
}

/// Checks `text`. `mine` is my personal dictionary (lower case).
pub fn run(text: &str, lex: &Lexicon, spelling: Spelling, mine: &HashSet<String>) -> Pass {
    let words = prose::words(text);
    // A long text repeats its words: each distinct one is looked up once.
    let mut seen: HashMap<String, Option<Kind>> = HashMap::new();
    let mut flags = Vec::new();
    for w in &words {
        let kind = seen
            .entry(w.text.clone())
            .or_insert_with(|| judge(&w.text, lex, spelling, mine))
            .clone();
        if let Some(kind) = kind {
            flags.push(Flag {
                line: w.line,
                start: w.start,
                end: w.end,
                word: w.text.clone(),
                kind,
            });
        }
    }
    Pass {
        words: words.len(),
        flags,
    }
}

/// One word's answer: `None` when it's fine.
fn judge(word: &str, lex: &Lexicon, spelling: Spelling, mine: &HashSet<String>) -> Option<Kind> {
    // Single letters (`s` of a stray `it`s`) are never flagged.
    if word.chars().count() < 2 {
        return None;
    }
    let word = word.replace('\u{2019}', "'");
    let lower = word.to_lowercase();
    if mine.contains(&lower) {
        return None;
    }
    // VarCon's spellings are lower case: `Spelled` at a sentence's start is spelled.
    let known = |w: &str| {
        lex.is_word(w, spelling)
            || lex.is_accepted_british(w)
            || lex.is_accepted_british(&lower_first(w))
    };
    // A possessive of something the list lacks: Kubernetes's, the Nguyens'.
    let base = word.strip_suffix("'s").unwrap_or(&word);
    if known(&word) || (base != word && (known(base) || mine.contains(&base.to_lowercase()))) {
        return homophones::CHECK_TRAPS
            .contains(&lower.as_str())
            .then(|| Kind::Trap {
                alternatives: homophones::confused_with(&lower),
            });
    }
    match lex.british_form(&word, spelling) {
        Some(british) => Some(Kind::American { british }),
        None => Some(Kind::NotAWord),
    }
}

fn lower_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// My personal dictionary (`zg`), in lower case.
pub fn personal_words(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT word FROM user_dict")?;
    stmt.query_map([], |r| r.get::<_, String>(0))?
        .map(|w| w.map(|w| w.to_lowercase()))
        .collect()
}

/// `zg`: the word is fine, here and in every text from now on.
pub fn add_personal_word(
    conn: &Connection,
    word: &str,
    now: jiff::Timestamp,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO user_dict (word, added_at) VALUES (?1, ?2)",
        params![
            word.replace('\u{2019}', "'").to_lowercase(),
            now.as_second()
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use crate::lex::build::{Sources, build};
    use crate::test_dir::TempDir;

    fn lexicon(dir: &TempDir) -> Lexicon {
        let sources = Sources::write_fixtures(dir.path());
        let words = [
            "I", "the", "colour", "is", "it", "a", "learnt", "learned", "practise", "practice",
            "loose", "lose", "my", "Ann's", "said", "fine", "everyday", "every", "day", "one",
            "We",
        ];
        std::fs::write(&sources.ise_words, words.join("\n")).unwrap();
        std::fs::write(&sources.ize_words, words.join("\n")).unwrap();
        std::fs::write(
            &sources.varcon,
            "A Cv: color / B C: colour\nA Cv: center / B C: centre\nA B: learned / B: learnt\nA Bv: focused / Bv: focussed\n",
        )
        .unwrap();
        let out = dir.path().join("lex.db");
        build(&sources, &out, |_| {}).unwrap();
        Lexicon::open(&out).unwrap()
    }

    fn kinds(pass: &Pass) -> Vec<(&str, &Kind)> {
        pass.flags
            .iter()
            .map(|f| (f.word.as_str(), &f.kind))
            .collect()
    }

    #[test]
    fn the_three_levels_and_traps() {
        let dir = TempDir::new("check");
        let lex = lexicon(&dir);
        let pass = run(
            "I learnt it, I learned it: the color is fine.\nThe colour is teh loose one.\n\
             Learned it. We focussed.",
            &lex,
            Spelling::Ise,
            &HashSet::new(),
        );
        assert_eq!(
            pass.words, 20,
            "Learned, a variant, is fine at a sentence's start"
        );
        assert_eq!(
            kinds(&pass),
            [
                (
                    "color",
                    &Kind::American {
                        british: "colour".into()
                    }
                ),
                ("teh", &Kind::NotAWord),
                (
                    "loose",
                    &Kind::Trap {
                        alternatives: vec!["lose"]
                    }
                ),
            ]
        );
        assert_eq!(
            (pass.flags[1].line, pass.flags[1].start, pass.flags[1].end),
            (1, 14, 17)
        );
    }

    #[test]
    fn my_words_and_possessives_pass() {
        let dir = TempDir::new("check-mine");
        let lex = lexicon(&dir);
        let mine = HashSet::from(["kubernetes".to_string()]);
        let pass = run(
            "Kubernetes and Kubernetes's are mine; Ann's too",
            &lex,
            Spelling::Ise,
            &mine,
        );
        let flagged: Vec<&str> = pass.flags.iter().map(|f| f.word.as_str()).collect();
        assert_eq!(
            flagged,
            ["and", "are", "mine", "too"],
            "only words the tiny list lacks"
        );
    }

    #[test]
    fn the_personal_dictionary_is_lower_case() {
        let ledger = Ledger::open_in_memory().unwrap();
        add_personal_word(ledger.conn(), "Kubernetes", jiff::Timestamp::UNIX_EPOCH).unwrap();
        add_personal_word(ledger.conn(), "kubernetes", jiff::Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(
            personal_words(ledger.conn()).unwrap(),
            HashSet::from(["kubernetes".to_string()])
        );
    }
}
