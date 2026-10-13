//! Putting the built-in words into the ledger, and the error log's first entry.
//!
//! Both are recorded in `meta`, so they happen once, whichever command opens the
//! ledger first:
//! - `builtin_version`: the pack files' fingerprint. When the packs change, the
//!   built-in words' content is updated; my mnemonics, captures and deletions stay.
//! - `seeded_outline`: "outline" (which I once wrote as "out line") is entry #1 of
//!   the error log, due today, so the very first card is a word I really got wrong.

use jiff::Timestamp;
use rusqlite::{Connection, params};

use crate::align::align;
use crate::day::{self, Calendar};
use crate::labels::{WordFacts, classify};
use crate::packs::{self, PackWord};

const BUILTIN_VERSION: &str = "builtin_version";
const SEEDED_OUTLINE: &str = "seeded_outline";

/// The error log's seed: the word and how I misspelt it.
const OUTLINE: &str = "outline";
const OUTLINE_TYPED: &str = "out line";

/// Brings the built-in words up to date and seeds the error log, as needed.
pub fn seed(conn: &mut Connection, now: Timestamp, calendar: &Calendar) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let version = packs::version();
    let stored: Option<String> = tx
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [BUILTIN_VERSION],
            |r| r.get(0),
        )
        .ok();
    if stored.as_deref() != Some(version.as_str()) {
        let library = packs::library();
        for word in &library.words {
            upsert_word(&tx, word, now)?;
        }
        set_meta(&tx, BUILTIN_VERSION, &version)?;
    }
    let seeded: Option<String> = tx
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [SEEDED_OUTLINE],
            |r| r.get(0),
        )
        .ok();
    if seeded.is_none() {
        seed_outline(&tx, now, calendar)?;
        set_meta(&tx, SEEDED_OUTLINE, "1")?;
    }
    tx.commit()
}

/// Adds a built-in word, or refreshes its content. Content columns are replaced only
/// on built-in words; a word I captured keeps what it has and only fills gaps.
fn upsert_word(conn: &Connection, word: &PackWord, now: Timestamp) -> rusqlite::Result<()> {
    let tags = serde_json::to_string(&word.tags).expect("tags serialise");
    conn.execute(
        "INSERT INTO words (headword, syllables, pos, definition, example, tip, tags, us_form,
                            origin, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'builtin', ?9)
         ON CONFLICT (headword) DO UPDATE SET
            syllables  = CASE WHEN origin LIKE 'builtin%' THEN excluded.syllables
                              ELSE COALESCE(syllables, excluded.syllables) END,
            pos        = CASE WHEN origin LIKE 'builtin%' THEN excluded.pos
                              ELSE COALESCE(pos, excluded.pos) END,
            definition = CASE WHEN origin LIKE 'builtin%' THEN excluded.definition
                              ELSE COALESCE(definition, excluded.definition) END,
            example    = CASE WHEN origin LIKE 'builtin%' THEN excluded.example
                              ELSE COALESCE(example, excluded.example) END,
            tip        = CASE WHEN origin LIKE 'builtin%' THEN excluded.tip
                              ELSE COALESCE(tip, excluded.tip) END,
            tags       = CASE WHEN origin LIKE 'builtin%' THEN excluded.tags ELSE tags END,
            us_form    = CASE WHEN origin LIKE 'builtin%' THEN excluded.us_form
                              ELSE COALESCE(us_form, excluded.us_form) END",
        params![
            word.headword,
            word.syllables,
            word.pos,
            word.definition,
            word.example,
            word.tip,
            tags,
            word.us_form,
            now.as_second(),
        ],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO cards (word_id) SELECT id FROM words WHERE headword = ?1",
        [&word.headword],
    )?;
    Ok(())
}

fn seed_outline(conn: &Connection, now: Timestamp, calendar: &Calendar) -> rusqlite::Result<()> {
    let outline = PackWord {
        headword: OUTLINE.into(),
        syllables: "out·line".into(),
        pos: "noun".into(),
        definition: "a general plan that gives the main points of something".into(),
        example: "She sketched an outline of the essay before she started.".into(),
        tip: "One word: out and line joined, like outside.".into(),
        us_form: None,
        tags: Vec::new(),
    };
    upsert_word(conn, &outline, now)?;
    let word_id: i64 =
        conn.query_row("SELECT id FROM words WHERE headword = ?1", [OUTLINE], |r| {
            r.get(0)
        })?;
    let today = day::key(calendar.day_of(now));
    let ops = align(OUTLINE_TYPED, OUTLINE);
    let labels = classify(OUTLINE_TYPED, OUTLINE, &ops, WordFacts::default());
    conn.execute(
        "INSERT INTO attempts (word_id, target, typed, correct, graded, context, ops, labels,
                               at, day)
         VALUES (?1, ?2, ?3, 0, 1, 'seed', ?4, ?5, ?6, ?7)",
        params![
            word_id,
            OUTLINE,
            OUTLINE_TYPED,
            serde_json::to_string(&ops).expect("ops serialise"),
            serde_json::to_string(&labels).expect("labels serialise"),
            now.as_second(),
            today,
        ],
    )?;
    // In the error log and due now, so it's the first card I see.
    conn.execute(
        "UPDATE cards SET due_day = ?2 WHERE word_id = ?1 AND due_day IS NULL",
        params![word_id, today],
    )?;
    Ok(())
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::tz::TimeZone;

    fn calendar() -> Calendar {
        Calendar::new(TimeZone::UTC, day::DEFAULT_DAY_STARTS)
    }

    fn now() -> Timestamp {
        "2026-10-13T10:00:00Z".parse().unwrap()
    }

    fn count(ledger: &Ledger, sql: &str) -> i64 {
        ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn seeded() -> Ledger {
        let mut ledger = Ledger::open_in_memory().unwrap();
        seed(ledger.conn_mut(), now(), &calendar()).unwrap();
        ledger
    }

    #[test]
    fn every_built_in_word_gets_a_card() {
        let ledger = seeded();
        let words = packs::library().words.len() as i64;
        assert_eq!(
            count(
                &ledger,
                "SELECT count(*) FROM words WHERE headword != 'outline'"
            ),
            words
        );
        assert_eq!(count(&ledger, "SELECT count(*) FROM cards"), words + 1);
    }

    #[test]
    fn outline_is_entry_one_of_the_error_log() {
        let ledger = seeded();
        let (headword, last_wrong): (String, String) = ledger
            .conn()
            .query_row("SELECT headword, last_wrong FROM error_log", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(
            (headword.as_str(), last_wrong.as_str()),
            ("outline", "out line")
        );
        let labels: String = ledger
            .conn()
            .query_row("SELECT labels FROM attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(labels, r#"["word_boundary"]"#);
        assert_eq!(
            count(
                &ledger,
                "SELECT count(*) FROM cards WHERE due_day = '2026-10-13'"
            ),
            1,
            "outline is due today"
        );
    }

    #[test]
    fn seeding_twice_changes_nothing() {
        let mut ledger = seeded();
        seed(ledger.conn_mut(), now(), &calendar()).unwrap();
        assert_eq!(count(&ledger, "SELECT count(*) FROM attempts"), 1);
        let words = packs::library().words.len() as i64;
        assert_eq!(count(&ledger, "SELECT count(*) FROM words"), words + 1);
    }

    #[test]
    fn a_pack_update_keeps_my_mnemonic_and_my_deletion() {
        let mut ledger = seeded();
        ledger
            .conn()
            .execute_batch(
                "UPDATE words SET mnemonic = 'a rat', deleted_at = 1, definition = 'old'
                 WHERE headword = 'separate';
                 UPDATE meta SET value = 'changed' WHERE key = 'builtin_version';",
            )
            .unwrap();
        seed(ledger.conn_mut(), now(), &calendar()).unwrap();
        let (mnemonic, deleted, definition): (String, Option<i64>, String) = ledger
            .conn()
            .query_row(
                "SELECT mnemonic, deleted_at, definition FROM words WHERE headword = 'separate'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(mnemonic, "a rat");
        assert_eq!(deleted, Some(1));
        assert_ne!(definition, "old", "the content was refreshed");
    }
}
