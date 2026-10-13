//! The numbers in the statusline: due cards, new words left today, today's misses,
//! and days practised in the last week.

use jiff::Timestamp;
use rusqlite::{Connection, named_params};

use crate::day::{self, Calendar};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub due: u32,
    pub new_left: u32,
    pub misses_today: u32,
    /// Days with at least one review, today and the 6 days before (`5/7d`).
    pub days_practised: u32,
}

/// Counts for the statusline at `now`.
///
/// `new_per_day` is the effective limit (the caller raises it while a plan runs).
/// Cards are due on a day; suspended cards and deleted words don't count.
pub fn status_counts(
    conn: &Connection,
    now: Timestamp,
    calendar: &Calendar,
    new_per_day: u32,
) -> rusqlite::Result<StatusCounts> {
    let today = calendar.day_of(now);
    let week_ago = today
        .checked_sub(jiff::Span::new().days(7))
        .expect("clock within jiff's range");
    let (today, week_ago) = (day::key(today), day::key(week_ago));
    let count = |sql: &str, params: &[(&str, &dyn rusqlite::ToSql)]| -> rusqlite::Result<u32> {
        conn.query_row(sql, params, |row| row.get(0))
    };

    // Cards whose word hasn't been deleted and that aren't suspended.
    const LIVE: &str = "cards c JOIN words w ON w.id = c.word_id
                        WHERE w.deleted_at IS NULL AND c.suspended = 0";

    let due = count(
        &format!("SELECT count(*) FROM {LIVE} AND c.due_day <= :today"),
        named_params! { ":today": today },
    )?;
    // New: never reviewed and not put in the queue some other way.
    let new_available = count(
        &format!("SELECT count(*) FROM {LIVE} AND c.stability IS NULL AND c.due_day IS NULL"),
        &[],
    )?;
    let introduced_today = count(
        "SELECT count(*) FROM cards WHERE introduced_day = :today",
        named_params! { ":today": today },
    )?;
    // The seeded 'outline' is in the error log but isn't a miss I made today.
    let misses_today = count(
        "SELECT count(*) FROM attempts
         WHERE day = :today AND correct = 0 AND graded = 1 AND context != 'seed'",
        named_params! { ":today": today },
    )?;
    let days_practised = count(
        "SELECT count(DISTINCT day) FROM reviews WHERE day > :week_ago AND day <= :today",
        named_params! { ":week_ago": week_ago, ":today": today },
    )?;

    Ok(StatusCounts {
        due,
        new_left: new_available.min(new_per_day.saturating_sub(introduced_today)),
        misses_today,
        days_practised,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::tz::TimeZone;

    /// 2026-10-12 10:00 UTC: with the default 04:00 start, still the day 2026-10-12.
    fn now() -> Timestamp {
        "2026-10-12T10:00:00Z".parse().unwrap()
    }

    fn insert_word(ledger: &Ledger, word: &str) -> i64 {
        ledger
            .conn()
            .execute(
                "INSERT INTO words (headword, origin, created_at) VALUES (?1, 'builtin', 0)",
                [word],
            )
            .unwrap();
        ledger.conn().last_insert_rowid()
    }

    /// A card with an optional stability, due day and introduction day.
    fn insert_card(
        ledger: &Ledger,
        word: &str,
        stability: Option<f64>,
        due_day: Option<&str>,
        introduced_day: Option<&str>,
    ) -> i64 {
        let id = insert_word(ledger, word);
        ledger
            .conn()
            .execute(
                "INSERT INTO cards (word_id, stability, due_day, introduced_day)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, stability, due_day, introduced_day],
            )
            .unwrap();
        id
    }

    fn counts(ledger: &Ledger, new_per_day: u32) -> StatusCounts {
        let calendar = Calendar::new(TimeZone::UTC, day::DEFAULT_DAY_STARTS);
        status_counts(ledger.conn(), now(), &calendar, new_per_day).unwrap()
    }

    #[test]
    fn empty_ledger_counts_nothing() {
        let ledger = Ledger::open_in_memory().unwrap();
        assert_eq!(counts(&ledger, 10), StatusCounts::default());
    }

    #[test]
    fn cards_are_due_on_or_after_their_day() {
        let ledger = Ledger::open_in_memory().unwrap();
        insert_card(&ledger, "a", Some(3.0), Some("2026-10-12"), None); // today
        insert_card(&ledger, "b", Some(3.0), Some("2026-10-01"), None); // overdue
        insert_card(&ledger, "c", Some(3.0), Some("2026-10-13"), None); // tomorrow
        insert_card(&ledger, "outline", None, Some("2026-10-12"), None); // queued, never reviewed
        assert_eq!(counts(&ledger, 10).due, 3);
    }

    #[test]
    fn deleted_and_suspended_words_are_not_due() {
        let ledger = Ledger::open_in_memory().unwrap();
        let deleted = insert_card(&ledger, "gone", Some(1.0), Some("2026-10-01"), None);
        let suspended = insert_card(&ledger, "paused", Some(1.0), Some("2026-10-01"), None);
        insert_card(&ledger, "kept", Some(1.0), Some("2026-10-01"), None);
        let conn = ledger.conn();
        conn.execute("UPDATE words SET deleted_at = 1 WHERE id = ?1", [deleted])
            .unwrap();
        conn.execute(
            "UPDATE cards SET suspended = 1 WHERE word_id = ?1",
            [suspended],
        )
        .unwrap();
        assert_eq!(counts(&ledger, 10).due, 1);
    }

    #[test]
    fn new_left_respects_the_daily_limit() {
        let ledger = Ledger::open_in_memory().unwrap();
        for i in 0..5 {
            insert_card(&ledger, &format!("new{i}"), None, None, None);
        }
        // Three introduced today, one yesterday.
        for i in 0..3 {
            insert_card(
                &ledger,
                &format!("today{i}"),
                Some(1.0),
                Some("2026-10-13"),
                Some("2026-10-12"),
            );
        }
        insert_card(
            &ledger,
            "yesterday",
            Some(1.0),
            Some("2026-10-13"),
            Some("2026-10-11"),
        );
        assert_eq!(
            counts(&ledger, 4).new_left,
            1,
            "limit 4, 3 introduced today"
        );
        assert_eq!(counts(&ledger, 10).new_left, 5, "only 5 new cards exist");
    }

    #[test]
    fn misses_today_count_graded_misses_but_not_the_seed() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = insert_word(&ledger, "weird");
        let conn = ledger.conn();
        // (correct, graded, context, day)
        for (correct, graded, context, day) in [
            (0, 1, "practice", "2026-10-12"), // counts
            (0, 0, "practice", "2026-10-12"), // a re-show after a miss
            (1, 1, "practice", "2026-10-12"), // right
            (0, 1, "try", "2026-10-12"),      // counts
            (0, 1, "seed", "2026-10-12"),     // the seeded 'outline'
            (0, 1, "practice", "2026-10-11"), // yesterday
        ] {
            conn.execute(
                "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                 VALUES (?1, 'weird', 'wierd', ?2, ?3, ?4, 0, ?5)",
                rusqlite::params![id, correct, graded, context, day],
            )
            .unwrap();
        }
        assert_eq!(counts(&ledger, 10).misses_today, 2);
    }

    fn insert_review(ledger: &Ledger, word_id: i64, day: &str) -> rusqlite::Result<usize> {
        ledger.conn().execute(
            "INSERT INTO reviews (word_id, at, day, rating, mode, elapsed_days,
                                  stability, difficulty, due_day)
             VALUES (?1, 0, ?2, 3, 'recall', 1, 1.0, 5.0, ?2)",
            rusqlite::params![word_id, day],
        )
    }

    #[test]
    fn days_practised_counts_distinct_days_in_the_last_week() {
        let ledger = Ledger::open_in_memory().unwrap();
        let a = insert_word(&ledger, "weird");
        let b = insert_word(&ledger, "rhythm");
        // Today (two cards), 3 and 6 days ago, and 7 days ago (outside the week).
        for (id, day) in [
            (a, "2026-10-12"),
            (b, "2026-10-12"),
            (a, "2026-10-09"),
            (a, "2026-10-06"),
            (a, "2026-10-05"),
        ] {
            insert_review(&ledger, id, day).unwrap();
        }
        assert_eq!(counts(&ledger, 10).days_practised, 3);
    }

    #[test]
    fn a_card_gets_one_review_per_day() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = insert_word(&ledger, "weird");
        insert_review(&ledger, id, "2026-10-12").unwrap();
        let err = insert_review(&ledger, id, "2026-10-12").unwrap_err();
        assert!(err.to_string().contains("UNIQUE"), "{err}");
    }
}
