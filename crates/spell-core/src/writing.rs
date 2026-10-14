//! Drafts and checked texts: one `writings` row per editor session, for errors per
//! 100 words.
//!
//! The row is made when the editor opens (so `zw` can log against it) and filled in
//! when it closes:
//! - **words**: prose words (code excluded).
//! - **errors**: distinct words flagged (not a word, or a trap), less the ones I passed
//!   with `zg`;
//! - **americanisms**: distinct American spellings flagged, less those I passed: register
//!   slips, kept apart from real errors.
//!
//! A checked text is measured at its first check, before I fix anything; a draft (or a
//! text that started empty) as it ends, over every check of it.
//!
//! A draft keeps its text (`:w` saves it). A checked text never does: other people's
//! emails stay out of the ledger. Only its counts and two hashes are kept, of the text as
//! it came and as I last saved it; a text matching either is already measured, so
//! checking, fixing, saving and checking again measures it once.

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::day;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `:draft`: my own free writing.
    Draft,
    /// `spell check`, `:e`: text I wrote elsewhere.
    Check,
}

impl Kind {
    fn column(self) -> &'static str {
        match self {
            Kind::Draft => "write",
            Kind::Check => "check",
        }
    }
}

/// What a draft aims for: `:draft 15m 200w`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Targets {
    pub words: Option<u32>,
    pub secs: Option<u32>,
}

/// Starts a writing session. A checked text already measured gets no row (`None`):
/// its words and errors are counted once. Only finished sessions count as measured (one
/// that died is measured next time), and an empty text is never "already measured".
pub fn start(
    conn: &Connection,
    kind: Kind,
    text: &str,
    targets: Targets,
    now: Timestamp,
    today: Date,
) -> rusqlite::Result<Option<i64>> {
    let hash =
        (kind == Kind::Check && !text.trim().is_empty()).then(|| format!("{:016x}", hash(text)));
    if let Some(hash) = &hash {
        let measured: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM writings
                            WHERE (hash = ?1 OR end_hash = ?1) AND ended_at IS NOT NULL)",
            [hash],
            |r| r.get(0),
        )?;
        if measured {
            return Ok(None);
        }
    }
    conn.execute(
        "INSERT INTO writings (kind, target_words, target_secs, hash, started_at, day)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            kind.column(),
            targets.words,
            targets.secs,
            hash,
            now.as_second(),
            day::key(today)
        ],
    )?;
    Ok(Some(conn.last_insert_rowid()))
}

/// `:w` on a draft: its text, kept in the ledger.
pub fn save_draft(conn: &Connection, id: i64, body: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE writings SET body = ?2 WHERE id = ?1 AND kind = 'write'",
        params![id, body],
    )?;
    Ok(())
}

/// What a writing session counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub words: usize,
    pub errors: usize,
    pub americanisms: usize,
}

/// Closing the editor: the counts, and when. `saved` is a checked text as I last saved
/// it (its hash is kept, never the text); `None` for a draft.
pub fn finish(
    conn: &Connection,
    id: i64,
    counts: Counts,
    saved: Option<&str>,
    now: Timestamp,
) -> rusqlite::Result<()> {
    let end_hash = saved
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("{:016x}", hash(t)));
    conn.execute(
        "UPDATE writings SET words = ?2, errors = ?3, americanisms = ?4, end_hash = ?5,
                             ended_at = ?6
         WHERE id = ?1",
        params![
            id,
            counts.words as i64,
            counts.errors as i64,
            counts.americanisms as i64,
            end_hash,
            now.as_second()
        ],
    )?;
    Ok(())
}

/// FNV-1a, 64 bits: small, and the same in every build (std's hasher isn't promised
/// to be).
pub fn hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;

    fn today() -> Date {
        jiff::civil::date(2026, 10, 14)
    }

    #[test]
    fn a_checked_text_is_measured_once_and_never_stored() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        let now = Timestamp::UNIX_EPOCH;
        let id = start(
            conn,
            Kind::Check,
            "Dear Ann",
            Targets::default(),
            now,
            today(),
        )
        .unwrap()
        .expect("a new text");
        // Not finished yet: not measured.
        let again = start(
            conn,
            Kind::Check,
            "Dear Ann",
            Targets::default(),
            now,
            today(),
        );
        assert!(again.unwrap().is_some());
        let counts = Counts {
            words: 2,
            errors: 1,
            americanisms: 0,
        };
        finish(conn, id, counts, Some("Dear Anne"), now).unwrap();
        save_draft(conn, id, "Dear Ann").unwrap();
        let body: Option<String> = conn
            .query_row("SELECT body FROM writings WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(body, None, "a checked text is never stored");
        assert_eq!(
            start(
                conn,
                Kind::Check,
                "Dear Ann",
                Targets::default(),
                now,
                today()
            )
            .unwrap(),
            None,
            "the same text again"
        );
        assert_eq!(
            start(
                conn,
                Kind::Check,
                "Dear Anne",
                Targets::default(),
                now,
                today()
            )
            .unwrap(),
            None,
            "the text as I saved it after fixing"
        );
        assert!(
            start(
                conn,
                Kind::Check,
                "Dear Bob",
                Targets::default(),
                now,
                today()
            )
            .unwrap()
            .is_some()
        );
    }

    #[test]
    fn an_empty_text_is_never_already_measured() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        let now = Timestamp::UNIX_EPOCH;
        let id = start(conn, Kind::Check, "", Targets::default(), now, today())
            .unwrap()
            .unwrap();
        let counts = Counts {
            words: 3,
            ..Counts::default()
        };
        finish(conn, id, counts, Some(""), now).unwrap();
        assert!(
            start(conn, Kind::Check, "\n", Targets::default(), now, today())
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn drafts_keep_their_text() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        let targets = Targets {
            words: Some(200),
            secs: Some(900),
        };
        let now = Timestamp::UNIX_EPOCH;
        let id = start(conn, Kind::Draft, "", targets, now, today())
            .unwrap()
            .unwrap();
        save_draft(conn, id, "My first draft.").unwrap();
        let body: Option<String> = conn
            .query_row("SELECT body FROM writings WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(body.as_deref(), Some("My first draft."));
        // Two drafts of the same text both count: only checked texts are hashed.
        assert!(
            start(conn, Kind::Draft, "", targets, now, today())
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn the_hash_is_stable() {
        assert_eq!(hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
