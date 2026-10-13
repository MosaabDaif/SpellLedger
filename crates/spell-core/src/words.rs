//! My words, for the `:words` list and the word view.

use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension};

/// A row of the `:words` list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub word_id: i64,
    pub headword: String,
    /// I captured it (rather than only having it from a pack).
    pub captured: bool,
    pub suspended: bool,
    /// `None` while new.
    pub due_day: Option<Date>,
    pub reviewed: bool,
    /// Graded misses, the seeded one included.
    pub misses: u32,
}

/// Every word I haven't deleted, A to Z (ignoring case).
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT w.id, w.headword, w.captured_at IS NOT NULL, COALESCE(c.suspended, 0),
                c.due_day, c.stability IS NOT NULL,
                (SELECT count(*) FROM attempts a
                  WHERE a.word_id = w.id AND a.graded = 1 AND a.correct = 0)
         FROM words w LEFT JOIN cards c ON c.word_id = w.id
         WHERE w.deleted_at IS NULL
         ORDER BY w.headword COLLATE NOCASE, w.id",
    )?;
    stmt.query_map([], |r| {
        let due: Option<String> = r.get(4)?;
        Ok(Row {
            word_id: r.get(0)?,
            headword: r.get(1)?,
            captured: r.get(2)?,
            suspended: r.get(3)?,
            due_day: due.and_then(|d| d.parse().ok()),
            reviewed: r.get(5)?,
            misses: r.get(6)?,
        })
    })?
    .collect()
}

/// Everything the word view shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub word_id: i64,
    pub headword: String,
    /// `builtin`, `capture` …
    pub origin: String,
    pub syllables: Option<String>,
    pub pos: Option<String>,
    pub definition: Option<String>,
    pub example: Option<String>,
    pub tip: Option<String>,
    pub mnemonic: Option<String>,
    pub captured_sentence: Option<String>,
    pub captured_source: Option<String>,
    pub tags: Vec<String>,
    pub suspended: bool,
    pub due_day: Option<String>,
    pub stability: Option<f64>,
    pub reviews: u32,
    pub misses: u32,
    /// My most recent wrong spelling.
    pub last_wrong: Option<String>,
}

pub fn details(conn: &Connection, word_id: i64) -> rusqlite::Result<Option<Details>> {
    conn.query_row(
        "SELECT w.id, w.headword, w.syllables, w.pos, w.definition, w.example, w.tip,
                w.mnemonic, w.captured_sentence, w.captured_source, w.tags,
                COALESCE(c.suspended, 0), c.due_day, c.stability, w.origin,
                (SELECT count(*) FROM reviews r WHERE r.word_id = w.id),
                (SELECT count(*) FROM attempts a
                  WHERE a.word_id = w.id AND a.graded = 1 AND a.correct = 0),
                (SELECT a.typed FROM attempts a
                  WHERE a.word_id = w.id AND a.graded = 1 AND a.correct = 0
                    AND lower(a.typed) <> lower(a.target)
                  ORDER BY a.at DESC, a.id DESC LIMIT 1)
         FROM words w LEFT JOIN cards c ON c.word_id = w.id
         WHERE w.id = ?1",
        [word_id],
        |r| {
            let tags: String = r.get(10)?;
            Ok(Details {
                word_id: r.get(0)?,
                headword: r.get(1)?,
                syllables: r.get(2)?,
                pos: r.get(3)?,
                definition: r.get(4)?,
                example: r.get(5)?,
                tip: r.get(6)?,
                mnemonic: r.get(7)?,
                captured_sentence: r.get(8)?,
                captured_source: r.get(9)?,
                tags: serde_json::from_str(&tags).unwrap_or_default(),
                suspended: r.get(11)?,
                due_day: r.get(12)?,
                stability: r.get(13)?,
                origin: r.get(14)?,
                reviews: r.get(15)?,
                misses: r.get(16)?,
                last_wrong: r.get(17)?,
            })
        },
    )
    .optional()
}

/// Why a syllable split can't be saved.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SplitError {
    #[error("the letters must spell {0}")]
    WrongLetters(String),
    #[error("built-in words keep their hand-written split")]
    BuiltIn,
}

/// `gs`: my own split of a word into syllables. `-`, `.` and `·` all mark a break
/// (stored as `·`); the letters must still spell the word. Empty removes the split.
/// Built-in words keep the split their pack gives them.
pub fn set_syllables(
    conn: &Connection,
    word_id: i64,
    text: &str,
) -> Result<Option<String>, SplitError> {
    let (headword, origin): (String, String) = conn
        .query_row(
            "SELECT headword, origin FROM words WHERE id = ?1",
            [word_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| SplitError::WrongLetters(String::new()))?;
    if origin.starts_with("builtin") {
        return Err(SplitError::BuiltIn);
    }
    let split: String = text
        .trim()
        .chars()
        .map(|c| if matches!(c, '-' | '.') { '·' } else { c })
        .collect();
    let split = (!split.is_empty()).then_some(split);
    if let Some(s) = &split
        && s.chars().filter(|&c| c != '·').collect::<String>() != headword
    {
        return Err(SplitError::WrongLetters(headword));
    }
    conn.execute(
        "UPDATE words SET syllables = ?2 WHERE id = ?1",
        rusqlite::params![word_id, split],
    )
    .map_err(|_| SplitError::WrongLetters(headword))?;
    Ok(split)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{self, Calendar};
    use crate::db::Ledger;
    use jiff::tz::TimeZone;

    fn seeded() -> Ledger {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let calendar = Calendar::new(TimeZone::UTC, day::DEFAULT_DAY_STARTS);
        crate::seed::seed(
            ledger.conn_mut(),
            "2026-10-14T09:00:00Z".parse().unwrap(),
            &calendar,
        )
        .unwrap();
        ledger
    }

    #[test]
    fn the_list_is_alphabetical_and_counts_misses() {
        let ledger = seeded();
        let rows = list(ledger.conn()).unwrap();
        assert_eq!(rows.len(), crate::packs::library().words.len() + 1);
        assert!(
            rows.windows(2)
                .all(|w| w[0].headword.to_lowercase() <= w[1].headword.to_lowercase())
        );
        let outline = rows.iter().find(|r| r.headword == "outline").unwrap();
        assert_eq!(outline.misses, 1, "the seeded miss");
        assert!(outline.due_day.is_some() && !outline.reviewed);
    }

    #[test]
    fn my_own_split_must_spell_the_word() {
        let ledger = seeded();
        let conn = ledger.conn();
        conn.execute(
            "INSERT INTO words (headword, origin, created_at) VALUES ('ephemeral', 'capture', 0)",
            [],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        assert_eq!(
            set_syllables(conn, id, " e-phem.er·al ")
                .unwrap()
                .as_deref(),
            Some("e·phem·er·al")
        );
        assert_eq!(
            set_syllables(conn, id, "e-phem-ral"),
            Err(SplitError::WrongLetters("ephemeral".into()))
        );
        assert_eq!(
            set_syllables(conn, id, "").unwrap(),
            None,
            "empty removes it"
        );
        let builtin: i64 = conn
            .query_row(
                "SELECT id FROM words WHERE headword = 'separate'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            set_syllables(conn, builtin, "se-pa-rate"),
            Err(SplitError::BuiltIn)
        );
    }

    #[test]
    fn details_show_my_last_wrong_spelling() {
        let ledger = seeded();
        let id: i64 = ledger
            .conn()
            .query_row("SELECT id FROM words WHERE headword = 'outline'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let d = details(ledger.conn(), id).unwrap().unwrap();
        assert_eq!(d.syllables.as_deref(), Some("out·line"));
        assert_eq!(d.last_wrong.as_deref(), Some("out line"));
        assert_eq!((d.reviews, d.misses), (0, 1));
        assert_eq!(details(ledger.conn(), 99_999).unwrap(), None);
    }
}
