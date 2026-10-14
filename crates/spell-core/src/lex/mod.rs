//! The dictionary data: `lex.db`, a separate SQLite file the app only reads.
//!
//! It holds the British word lists (Hunspell en_GB, -ise and -ize), VarCon's spelling
//! variants, Open English WordNet's definitions and the British hyphenation patterns.
//! It can be rebuilt at any time (the Nix package builds it; elsewhere
//! `spell data build`), so it never holds anything of mine: `ledger.db` does, and a
//! captured word copies what it needs from here.
//!
//! - [`build`] writes the file from the downloaded sources.
//! - [`Lexicon`] answers questions about a word.

pub mod build;
pub mod sentences;
pub mod varcon;
pub mod wordnet;

use std::cell::OnceCell;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::hyphen::Patterns;
use crate::options::Spelling;
use varcon::Mark;

/// Bumped when the tables change, so an old `lex.db` asks to be rebuilt.
pub const FORMAT: u32 = 3;

/// The tables. Word-list membership is a bit set: 1 for the -ise list, 2 for -ize.
const SCHEMA: &str = "
CREATE TABLE info (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
-- freq: how often the word (in lower case) occurs in the sentence corpora, for
-- ranking suggestions; 0 without them.
CREATE TABLE words (
    word  TEXT    PRIMARY KEY,
    lists INTEGER NOT NULL,
    freq  INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;
CREATE TABLE rep (pattern TEXT NOT NULL, replacement TEXT NOT NULL);
CREATE TABLE variants (
    line     INTEGER NOT NULL,
    word     TEXT    NOT NULL,
    american TEXT,
    british  TEXT,
    oxford   TEXT
);
CREATE INDEX variants_word ON variants(word);
CREATE INDEX variants_line ON variants(line);
CREATE TABLE senses (
    key        TEXT    NOT NULL,
    lemma      TEXT    NOT NULL,
    pos        TEXT    NOT NULL,
    rank       INTEGER NOT NULL,
    definition TEXT    NOT NULL,
    example    TEXT
);
CREATE INDEX senses_key ON senses(key, rank);
-- Up to 3 example sentences per word of the British list (the word as it appears:
-- organised and organise are separate), lowest score best.
CREATE TABLE sentences (
    word   TEXT    NOT NULL,
    rank   INTEGER NOT NULL,
    score  INTEGER NOT NULL,
    text   TEXT    NOT NULL,
    source TEXT    NOT NULL CHECK (source IN ('tatoeba', 'leipzig'))
);
CREATE INDEX sentences_word ON sentences(word, score);
";

const ISE_LIST: i64 = 1;
const IZE_LIST: i64 = 2;

#[derive(Debug, thiserror::Error)]
pub enum LexError {
    #[error("no dictionary data at {0} (see `spell data`)")]
    Missing(String),
    #[error("{path} is from an older version: rebuild it with `spell data build`")]
    OldFormat { path: String },
    #[error("could not read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("could not read {path}: {source}")]
    Xml {
        path: String,
        source: quick_xml::Error,
    },
    #[error("missing source files:\n{0}")]
    MissingSources(String),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
}

/// A word's first meaning, as copied into a captured word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sense {
    pub pos: String,
    pub definition: String,
    pub example: Option<String>,
}

pub struct Lexicon {
    conn: Connection,
    patterns: OnceCell<Option<Patterns>>,
    /// Every word of each spelling's list with its frequency, loaded on first use
    /// (suggestions scan them all).
    words: OnceCell<Vec<(String, u32, i64)>>,
}

impl Lexicon {
    /// Opens `lex.db` read-only.
    pub fn open(path: &Path) -> Result<Lexicon, LexError> {
        if !path.exists() {
            return Err(LexError::Missing(path.display().to_string()));
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let format: Option<String> = conn
            .query_row("SELECT value FROM info WHERE key = 'format'", [], |r| {
                r.get(0)
            })
            .optional()
            .unwrap_or(None);
        if format.as_deref() != Some(FORMAT.to_string().as_str()) {
            return Err(LexError::OldFormat {
                path: path.display().to_string(),
            });
        }
        Ok(Lexicon {
            conn,
            patterns: OnceCell::new(),
            words: OnceCell::new(),
        })
    }

    /// A fact about the build: `built_at`, `wordnet` …
    pub fn info(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM info WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    /// In the British word list for this spelling. Oxford spelling accepts both lists
    /// (organize, and also organise, analyse and learnt, which the -ize list lacks).
    /// A capital at the start is forgiven: "Colour" at the start of a sentence.
    pub fn is_word(&self, word: &str, spelling: Spelling) -> bool {
        let lists = match spelling {
            Spelling::Ise => ISE_LIST,
            Spelling::Oxford => ISE_LIST | IZE_LIST,
        };
        let lookup = |w: &str| -> bool {
            self.conn
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM words WHERE word = ?1 AND lists & ?2)",
                    params![w, lists],
                    |r| r.get(0),
                )
                .unwrap_or(false)
        };
        lookup(word) || lookup(&lower_first(word))
    }

    /// Every word of the list for this spelling, with how often it occurs in the
    /// corpora. Loaded once (about 110,000 words).
    pub fn all_words(&self, spelling: Spelling) -> impl Iterator<Item = (&str, u32)> {
        let lists = match spelling {
            Spelling::Ise => ISE_LIST,
            Spelling::Oxford => ISE_LIST | IZE_LIST,
        };
        let words = self.words.get_or_init(|| {
            let Ok(mut stmt) = self.conn.prepare("SELECT word, freq, lists FROM words") else {
                return Vec::new();
            };
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        });
        words
            .iter()
            .filter(move |(_, _, l)| l & lists != 0)
            .map(|(w, f, _)| (w.as_str(), *f))
    }

    /// How often the word occurs in the sentence corpora (in lower case); 0 if never,
    /// or if it's not in the list.
    pub fn freq(&self, word: &str) -> u32 {
        self.conn
            .query_row("SELECT freq FROM words WHERE word = ?1", [word], |r| {
                r.get(0)
            })
            .unwrap_or(0)
    }

    /// Hunspell's REP table: common misspellings as (wrong, right) pieces, `_` for
    /// a space (`alot` → `a_lot`).
    pub fn rep(&self) -> Vec<(String, String)> {
        let Ok(mut stmt) = self
            .conn
            .prepare_cached("SELECT pattern, replacement FROM rep")
        else {
            return Vec::new();
        };
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    /// In either word list with exactly this spelling, capitals and all.
    pub fn has_exact(&self, word: &str) -> bool {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM words WHERE word = ?1)",
                [word],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    /// The word's first sense in WordNet.
    pub fn sense(&self, word: &str) -> Option<Sense> {
        self.senses(word).into_iter().next()
    }

    /// All the word's senses, most common first.
    pub fn senses(&self, word: &str) -> Vec<Sense> {
        let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT pos, definition, example FROM senses WHERE key = ?1 ORDER BY rank, rowid",
        ) else {
            return Vec::new();
        };
        stmt.query_map([word.to_lowercase()], |r| {
            Ok(Sense {
                pos: r.get(0)?,
                definition: r.get(1)?,
                example: r.get(2)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// The sense to copy into a captured word: the first whose gloss doesn't give the
    /// word away (a gloss for "outline" that says "outlined" would, on the Recall
    /// card). If every gloss does, the first, with the giveaway words gapped.
    pub fn sense_for_card(&self, word: &str) -> Option<Sense> {
        let senses = self.senses(word);
        if let Some(clean) = senses
            .iter()
            .find(|s| !crate::cloze::gives_away(&s.definition, word))
        {
            return Some(clean.clone());
        }
        senses.into_iter().next().map(|s| Sense {
            definition: crate::cloze::mask_stem(&s.definition, word),
            ..s
        })
    }

    /// Up to 3 example sentences for the word or its regular forms (organise,
    /// organised …), best first: Tatoeba before Leipzig. Already respelt British.
    pub fn sentences(&self, word: &str) -> Vec<String> {
        let forms = crate::cloze::forms(word);
        let marks = vec!["?"; forms.len()].join(", ");
        let sql = format!(
            "SELECT text FROM sentences WHERE word IN ({marks}) ORDER BY score, rank LIMIT 9"
        );
        let Ok(mut stmt) = self.conn.prepare(&sql) else {
            return Vec::new();
        };
        let mut out: Vec<String> = Vec::new();
        if let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(forms.iter()), |r| r.get(0)) {
            for text in rows.flatten() {
                if !out.contains(&text) && out.len() < sentences::PER_WORD {
                    out.push(text);
                }
            }
        }
        out
    }

    /// The British spelling, when `word` is an American one where British English has
    /// a clear preference: color → colour, center → centre, and organize → organise
    /// under -ise spelling. `None` for a word the British list has (program, check),
    /// or one VarCon doesn't know.
    pub fn british_form(&self, word: &str, spelling: Spelling) -> Option<String> {
        // Only a spelling American English really writes: focussed is a British
        // variant (VarCon: American `v`), not an Americanism.
        if self.is_word(word, spelling)
            || !(self.is_american(word) || self.is_american(&lower_first(word)))
        {
            return None;
        }
        let region = match spelling {
            Spelling::Ise => "british",
            Spelling::Oxford => "oxford",
        };
        // The word must not be good British itself: learned is an equal British form.
        let not_british = |mark: Option<Mark>| !mark.is_some_and(Mark::is_good);
        self.other_spelling(word, region, not_british, Mark::Preferred)
            .or_else(|| {
                let lower = lower_first(word);
                (lower != word)
                    .then(|| self.other_spelling(&lower, region, not_british, Mark::Preferred))
                    .flatten()
            })
    }

    /// The American spelling of a British one, if it differs: colour → color. Copied
    /// into a captured word, where the classifier reads it.
    pub fn us_form(&self, word: &str) -> Option<String> {
        // On one and the same line: the word is the British spelling, the other the
        // American one, and British English doesn't also write the other (learnt has
        // learned). Nor is the other a British word in its own right: practice, license,
        // meter and curb are all good British, so typing them is never an Americanism. A word is on several lines (practise, metre), so it's decided
        // line by line, never from whichever line comes first.
        self.conn
            .query_row(
                "SELECT o.word FROM variants w JOIN variants o ON o.line = w.line
                 WHERE w.word = ?1 AND o.word != ?1 AND w.british = 'p'
                   AND o.american = 'p' AND COALESCE(o.british, '') NOT IN ('p', '.')
                   AND NOT EXISTS (SELECT 1 FROM words l WHERE l.word = o.word AND l.lists & 1)
                 ORDER BY w.line LIMIT 1",
                [word],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Spellings Oxford spelling accepts for `word` besides itself: organize for
    /// organise. Not analyze: Oxford keeps -yse.
    pub fn oxford_forms(&self, word: &str) -> Vec<String> {
        // Only on a line where the word itself is British, and only an -ize respelling
        // of it: practise and practice share a line where practise isn't British, and
        // licence/license or programme/program aren't -ise/-ize pairs at all.
        let mut stmt = match self.conn.prepare_cached(
            "SELECT DISTINCT o.word FROM variants w JOIN variants o ON o.line = w.line
             WHERE w.word = ?1 AND o.word != ?1 AND w.british IN ('p', '.')
               AND o.oxford IN ('p', '.')",
        ) {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([word], |r| r.get::<_, String>(0))
            .map(|rows| {
                rows.flatten()
                    .filter(|form| crate::grade::is_ize_form(word, form))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// VarCon marks it as American English writes it (preferred or equal).
    fn is_american(&self, word: &str) -> bool {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM variants WHERE word = ?1 AND american IN ('p', '.'))",
                [word],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    /// A spelling British English writes, if less often: VarCon's preferred, equal or
    /// `v` (a common variant: focussed). What the check pass lets through.
    pub fn is_accepted_british(&self, word: &str) -> bool {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM variants WHERE word = ?1
                                AND british IN ('p', '.', 'v'))",
                [word],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    /// A spelling VarCon marks as good British (preferred or equal), though the
    /// Hunspell list may lack it: spelled, spoiled.
    pub fn is_british_variant(&self, word: &str) -> bool {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM variants WHERE word = ?1 AND british IN ('p', '.'))",
                [word],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    /// The word in syllables from the British hyphenation patterns: `col·our`. `None`
    /// if this `lex.db` has no patterns.
    pub fn syllables(&self, word: &str) -> Option<String> {
        let patterns = self
            .patterns
            .get_or_init(|| self.info("hyphenation").map(|text| Patterns::parse(&text)));
        patterns.as_ref().map(|p| p.syllables(word))
    }

    /// Another spelling on a line with `word`, marked `want` in `region`, provided
    /// `word` itself passes `word_mark` there.
    fn other_spelling(
        &self,
        word: &str,
        region: &str,
        word_mark: impl Fn(Option<Mark>) -> bool,
        want: Mark,
    ) -> Option<String> {
        let sql = format!(
            "SELECT w.{region}, o.word FROM variants w JOIN variants o ON o.line = w.line
             WHERE w.word = ?1 AND o.word != ?1 AND o.{region} = ?2
             ORDER BY w.line"
        );
        let mut stmt = self.conn.prepare(&sql).ok()?;
        let rows = stmt
            .query_map(params![word, want.code().to_string()], |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
            })
            .ok()?;
        for (mark, other) in rows.flatten() {
            let mark = mark
                .and_then(|m| m.chars().next())
                .and_then(Mark::from_code);
            if word_mark(mark) {
                return Some(other);
            }
        }
        None
    }
}

/// "Colour" → "colour": only the first letter.
fn lower_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_dir::TempDir;
    use build::Sources;

    /// A tiny `lex.db` built from fixtures: enough for capture and grading tests.
    pub(crate) fn fixture() -> (TempDir, Lexicon) {
        let dir = TempDir::new("lex");
        let sources = Sources::write_fixtures(dir.path());
        let out = dir.path().join("lex.db");
        build::build(&sources, &out, |_| {}).unwrap();
        let lex = Lexicon::open(&out).unwrap();
        (dir, lex)
    }

    #[test]
    fn word_lists_follow_the_spelling_option() {
        let (_dir, lex) = fixture();
        assert!(lex.is_word("colour", Spelling::Ise));
        assert!(
            lex.is_word("Colour", Spelling::Ise),
            "a capital at the start"
        );
        assert!(!lex.is_word("color", Spelling::Ise));
        assert!(!lex.is_word("organize", Spelling::Ise));
        assert!(lex.is_word("organize", Spelling::Oxford));
        assert!(
            lex.is_word("organise", Spelling::Oxford),
            "Oxford accepts both lists"
        );
    }

    #[test]
    fn american_forms_have_british_ones() {
        let (_dir, lex) = fixture();
        assert_eq!(
            lex.british_form("color", Spelling::Ise).as_deref(),
            Some("colour")
        );
        assert_eq!(
            lex.british_form("Color", Spelling::Ise).as_deref(),
            Some("colour")
        );
        assert_eq!(
            lex.british_form("organize", Spelling::Ise).as_deref(),
            Some("organise")
        );
        assert_eq!(
            lex.british_form("organize", Spelling::Oxford),
            None,
            "-ize is Oxford"
        );
        assert_eq!(
            lex.british_form("analyze", Spelling::Oxford).as_deref(),
            Some("analyse")
        );
        assert_eq!(
            lex.british_form("program", Spelling::Ise),
            None,
            "in the British list"
        );
        assert_eq!(lex.british_form("colour", Spelling::Ise), None);
        assert_eq!(
            lex.british_form("learned", Spelling::Ise),
            None,
            "an equal British form"
        );
    }

    #[test]
    fn us_forms_and_oxford_forms() {
        let (_dir, lex) = fixture();
        assert_eq!(lex.us_form("colour").as_deref(), Some("color"));
        assert_eq!(lex.us_form("outline"), None);
        assert_eq!(lex.oxford_forms("organise"), vec!["organize".to_string()]);
        assert!(lex.oxford_forms("analyse").is_empty(), "Oxford keeps -yse");
    }

    /// Cases the M3 review found against the real VarCon.
    #[test]
    fn variants_are_decided_line_by_line() {
        let (_dir, lex) = fixture();
        assert!(
            lex.oxford_forms("practise").is_empty(),
            "practice is no -ize form of it"
        );
        assert!(lex.oxford_forms("licence").is_empty());
        assert_eq!(
            lex.us_form("metre").as_deref(),
            Some("meter"),
            "from the line that pairs them"
        );
        assert!(
            lex.is_british_variant("spelled"),
            "VarCon's equal British form"
        );
        assert!(!lex.is_british_variant("color"));
    }

    #[test]
    fn senses_and_syllables() {
        let (_dir, lex) = fixture();
        let sense = lex.sense("Ephemeral").unwrap();
        assert_eq!(sense.pos, "adjective");
        assert_eq!(sense.definition, "lasting a very short time");
        assert_eq!(lex.syllables("ephemeral").as_deref(), Some("eph·em·eral"));
    }

    #[test]
    fn a_missing_file_says_where_it_looked() {
        let err = Lexicon::open(Path::new("/nowhere/lex.db")).err().unwrap();
        assert_eq!(
            err.to_string(),
            "no dictionary data at /nowhere/lex.db (see `spell data`)"
        );
    }
}
