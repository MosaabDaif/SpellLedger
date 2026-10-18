//! A word as practice sees it: what the card shows, its FSRS state, and its mode.

use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::day;
use crate::scheduler::Memory;

/// How a card is shown. Worked out from the word's history each time, never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Look, cover, write: the word is shown first, then covered. Never graded.
    Study,
    /// The definition and the gapped sentence; I type the word.
    Recall,
    /// Only the gapped sentence on screen; text-to-speech says the word, then the
    /// sentence, and I type the word. Graded as Recall is.
    Listen,
}

impl Mode {
    /// Recall or Listen: typed from memory, and graded.
    pub fn recalls(self) -> bool {
        matches!(self, Mode::Recall | Mode::Listen)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub word_id: i64,
    pub headword: String,
    pub syllables: Option<String>,
    pub pos: Option<String>,
    pub definition: Option<String>,
    pub example: Option<String>,
    /// The sentence I captured it from, if I did.
    pub captured_sentence: Option<String>,
    /// More sentences of mine, from capturing it again (up to two more).
    pub my_sentences: Vec<String>,
    /// Graded reviews so far: which example sentence is shown turns on it.
    pub reps: u32,
    pub tip: Option<String>,
    pub mnemonic: Option<String>,
    pub tags: Vec<String>,
    pub us_form: Option<String>,
    /// `None` until the first graded review.
    pub memory: Option<Memory>,
    pub due_day: Option<Date>,
    pub last_review_day: Option<Date>,
    pub suspended: bool,
}

impl Card {
    /// The word in syllables (`ac·com·mo·date`), or plain if it has none.
    pub fn syllabled(&self) -> &str {
        self.syllables.as_deref().unwrap_or(&self.headword)
    }

    /// Due on or before `today`, or never reviewed but put in the queue (a word from
    /// the error log, a new word already shown in Study).
    pub fn is_due(&self, today: Date) -> bool {
        self.due_day.is_some_and(|d| d <= today)
    }
}

pub fn load(conn: &Connection, word_id: i64) -> rusqlite::Result<Option<Card>> {
    let Some(mut card) = load_row(conn, word_id)? else {
        return Ok(None);
    };
    card.my_sentences = crate::capture::more_sentences(conn, word_id)?;
    Ok(Some(card))
}

/// A deleted word (or one not there at all) isn't shown, though its history stays.
pub fn deleted(conn: &Connection, word_id: i64) -> rusqlite::Result<bool> {
    let live: Option<bool> = conn
        .query_row(
            "SELECT deleted_at IS NULL FROM words WHERE id = ?1",
            [word_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(live != Some(true))
}

fn load_row(conn: &Connection, word_id: i64) -> rusqlite::Result<Option<Card>> {
    conn.query_row(
        "SELECT w.id, w.headword, w.syllables, w.pos, w.definition, w.example, w.tip,
                w.mnemonic, w.tags, w.us_form,
                c.stability, c.difficulty, c.due_day, c.last_review_day, c.suspended,
                w.captured_sentence, c.reps
         FROM words w JOIN cards c ON c.word_id = w.id
         WHERE w.id = ?1",
        [word_id],
        |r| {
            let tags: String = r.get(8)?;
            let stability: Option<f64> = r.get(10)?;
            let difficulty: Option<f64> = r.get(11)?;
            Ok(Card {
                word_id: r.get(0)?,
                headword: r.get(1)?,
                syllables: r.get(2)?,
                pos: r.get(3)?,
                definition: r.get(4)?,
                example: r.get(5)?,
                tip: r.get(6)?,
                mnemonic: r.get(7)?,
                tags: serde_json::from_str(&tags).unwrap_or_default(),
                us_form: r.get(9)?,
                memory: stability
                    .zip(difficulty)
                    .map(|(stability, difficulty)| Memory {
                        stability,
                        difficulty,
                    }),
                due_day: parse_day(r.get(12)?),
                last_review_day: parse_day(r.get(13)?),
                suspended: r.get(14)?,
                captured_sentence: r.get(15)?,
                my_sentences: Vec::new(),
                reps: r.get(16)?,
            })
        },
    )
    .optional()
}

fn parse_day(key: Option<String>) -> Option<Date> {
    key.and_then(|k| k.parse().ok())
}

/// Study if the word has no graded attempt yet, or its last two were wrong. Listen
/// once its stability passes `listen_after` days (`None`: no text-to-speech now) and
/// its last graded answer was right, so a miss drops it back to Recall. Otherwise
/// Recall.
///
/// A word with one graded miss and nothing else (the seeded "outline", a word I got
/// wrong in `spell try`) is in Recall: I've tried it, so I type it from memory.
pub fn mode_of(
    conn: &Connection,
    word_id: i64,
    listen_after: Option<u32>,
) -> rusqlite::Result<Mode> {
    let last = last_two_graded(conn, word_id)?;
    if matches!(last.as_slice(), [] | [false, false]) {
        return Ok(Mode::Study);
    }
    let stability: Option<f64> = conn
        .query_row(
            "SELECT stability FROM cards WHERE word_id = ?1",
            [word_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let listen = listen_after
        .zip(stability)
        .is_some_and(|(days, s)| s > f64::from(days));
    Ok(if listen && last[0] {
        Mode::Listen
    } else {
        Mode::Recall
    })
}

/// Whether the word's last two graded attempts were both wrong ("missed twice"): the
/// retype after such a miss is covered.
pub fn missed_twice(conn: &Connection, word_id: i64) -> rusqlite::Result<bool> {
    Ok(last_two_graded(conn, word_id)? == [false, false])
}

/// Whether the word's last two graded attempts were right, newest first. `:test` answers
/// don't count: they measure, so a test never changes how a card is shown.
fn last_two_graded(conn: &Connection, word_id: i64) -> rusqlite::Result<Vec<bool>> {
    let mut stmt = conn.prepare_cached(
        "SELECT correct FROM attempts WHERE word_id = ?1 AND graded = 1 AND context <> 'test'
         ORDER BY at DESC, id DESC LIMIT 2",
    )?;
    stmt.query_map([word_id], |r| r.get(0))?.collect()
}

/// Whether the word already has its graded review for `day`.
pub fn reviewed_on(conn: &Connection, word_id: i64, day: Date) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM reviews WHERE word_id = ?1 AND day = ?2)",
        params![word_id, day::key(day)],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;

    /// A word with these graded answers, oldest first (`true` = right).
    fn word_with(answers: &[bool]) -> (Ledger, i64) {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        conn.execute(
            "INSERT INTO words (headword, origin, created_at) VALUES ('separate', 'builtin', 0)",
            [],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        for (at, right) in answers.iter().enumerate() {
            conn.execute(
                "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                 VALUES (?1, 'separate', 'x', ?2, 1, 'practice', ?3, '2026-10-13')",
                params![id, right, at as i64],
            )
            .unwrap();
        }
        (ledger, id)
    }

    fn mode(answers: &[bool]) -> Mode {
        let (ledger, id) = word_with(answers);
        mode_of(ledger.conn(), id, None).unwrap()
    }

    #[test]
    fn the_mode_follows_the_graded_history() {
        assert_eq!(mode(&[]), Mode::Study, "never tried: study it first");
        assert_eq!(
            mode(&[false]),
            Mode::Recall,
            "one miss (the seeded outline): recall"
        );
        assert_eq!(mode(&[true]), Mode::Recall);
        assert_eq!(
            mode(&[true, false]),
            Mode::Recall,
            "one miss after a success"
        );
        assert_eq!(
            mode(&[true, false, false]),
            Mode::Study,
            "missed twice in a row"
        );
        assert_eq!(
            mode(&[false, false, true]),
            Mode::Recall,
            "a success lifts it again"
        );
    }

    #[test]
    fn a_stable_card_is_listened_to_until_a_miss() {
        let stable = |answers: &[bool]| {
            let (ledger, id) = word_with(answers);
            ledger
                .conn()
                .execute(
                    "INSERT INTO cards (word_id, stability) VALUES (?1, 30)",
                    [id],
                )
                .unwrap();
            (
                mode_of(ledger.conn(), id, Some(21)).unwrap(),
                mode_of(ledger.conn(), id, Some(40)).unwrap(),
                mode_of(ledger.conn(), id, None).unwrap(),
            )
        };
        assert_eq!(
            stable(&[true, true]),
            (Mode::Listen, Mode::Recall, Mode::Recall),
            "past listen_after_days, and only with text-to-speech"
        );
        assert_eq!(
            stable(&[true, false]).0,
            Mode::Recall,
            "a miss drops it back to Recall"
        );
    }

    #[test]
    fn ungraded_attempts_do_not_count() {
        let (ledger, id) = word_with(&[true, false, false]);
        // A retype after the misses is right, but it's a copy: still Study.
        ledger
            .conn()
            .execute(
                "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                 VALUES (?1, 'separate', 'separate', 1, 0, 'practice', 99, '2026-10-13')",
                [id],
            )
            .unwrap();
        assert_eq!(mode_of(ledger.conn(), id, None).unwrap(), Mode::Study);
        assert!(missed_twice(ledger.conn(), id).unwrap());
    }
}
