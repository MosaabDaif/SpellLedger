//! The numbers in the statusline: due cards, new words left today, today's misses,
//! and days practised in the last week.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::{Connection, named_params};

use crate::day;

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
/// Review cards are due for the whole of their due day; learning steps are minutes
/// long, so those are due only once their time has passed. Deleted words don't count.
pub fn status_counts(
    conn: &Connection,
    now: Timestamp,
    tz: &TimeZone,
    new_per_day: u32,
) -> rusqlite::Result<StatusCounts> {
    let today = day::day_of(now, tz);
    let (today_start, tomorrow_start) = day::bounds(today, tz);
    let week_ago = today
        .checked_sub(jiff::Span::new().days(7))
        .expect("clock within jiff's range");
    let count = |sql: &str, params: &[(&str, &dyn rusqlite::ToSql)]| -> rusqlite::Result<u32> {
        conn.query_row(sql, params, |row| row.get(0))
    };

    // Cards whose word hasn't been deleted.
    const LIVE: &str = "cards c JOIN words w ON w.id = c.word_id AND w.deleted_at IS NULL";

    let due = count(
        &format!(
            "SELECT count(*) FROM {LIVE}
             WHERE c.suspended = 0
               AND ((c.state = 'review' AND c.due < :tomorrow)
                 OR (c.state IN ('learning', 'relearning') AND c.due <= :now))"
        ),
        named_params! { ":tomorrow": tomorrow_start.as_second(), ":now": now.as_second() },
    )?;
    let new_available = count(
        &format!("SELECT count(*) FROM {LIVE} WHERE c.suspended = 0 AND c.state = 'new'"),
        &[],
    )?;
    let introduced_today = count(
        "SELECT count(*) FROM cards WHERE introduced_at >= :today",
        named_params! { ":today": today_start.as_second() },
    )?;
    // The seeded 'outline' is in the error log but isn't a miss I made today.
    let misses_today = count(
        "SELECT count(*) FROM attempts
         WHERE day = :today AND correct = 0 AND graded = 1 AND context != 'seed'",
        named_params! { ":today": day::key(today) },
    )?;
    let days_practised = count(
        "SELECT count(DISTINCT day) FROM reviews WHERE day > :week_ago AND day <= :today",
        named_params! { ":week_ago": day::key(week_ago), ":today": day::key(today) },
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

    const HOUR: i64 = 3600;
    const DAY: i64 = 24 * HOUR;

    /// 2026-10-12 10:00 UTC: the day 2026-10-12 runs from 04:00 to 04:00 UTC.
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

    fn insert_card(
        ledger: &Ledger,
        word: &str,
        state: &str,
        due: Option<i64>,
        introduced_at: Option<i64>,
    ) -> i64 {
        let id = insert_word(ledger, word);
        ledger
            .conn()
            .execute(
                "INSERT INTO cards (word_id, state, due, introduced_at) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, state, due, introduced_at],
            )
            .unwrap();
        id
    }

    fn counts(ledger: &Ledger, new_per_day: u32) -> StatusCounts {
        status_counts(ledger.conn(), now(), &TimeZone::UTC, new_per_day).unwrap()
    }

    #[test]
    fn empty_ledger_counts_nothing() {
        let ledger = Ledger::open_in_memory().unwrap();
        assert_eq!(counts(&ledger, 10), StatusCounts::default());
    }

    #[test]
    fn reviews_are_due_all_day_but_learning_steps_only_when_reached() {
        let ledger = Ledger::open_in_memory().unwrap();
        let now = now().as_second();
        insert_card(&ledger, "a", "review", Some(now + 6 * HOUR), None); // later today
        insert_card(&ledger, "b", "review", Some(now + 17 * HOUR), None); // 03:00 tomorrow: still today
        insert_card(&ledger, "c", "review", Some(now + 19 * HOUR), None); // 05:00 tomorrow
        insert_card(&ledger, "d", "learning", Some(now - 60), None); // step passed
        insert_card(&ledger, "e", "relearning", Some(now + 600), None); // in 10 minutes
        assert_eq!(counts(&ledger, 10).due, 3);
    }

    #[test]
    fn deleted_and_suspended_words_are_not_due() {
        let ledger = Ledger::open_in_memory().unwrap();
        let deleted = insert_card(&ledger, "gone", "review", Some(0), None);
        let suspended = insert_card(&ledger, "paused", "review", Some(0), None);
        insert_card(&ledger, "kept", "review", Some(0), None);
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
        let now = now().as_second();
        for i in 0..5 {
            insert_card(&ledger, &format!("new{i}"), "new", None, None);
        }
        // Three introduced today, one yesterday.
        for i in 0..3 {
            insert_card(
                &ledger,
                &format!("today{i}"),
                "learning",
                Some(now + 60),
                Some(now - HOUR),
            );
        }
        insert_card(
            &ledger,
            "yesterday",
            "review",
            Some(now + DAY),
            Some(now - DAY),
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
            (0, 0, "practice", "2026-10-12"), // a repeat in the session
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

    #[test]
    fn days_practised_counts_distinct_days_in_the_last_week() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = insert_word(&ledger, "weird");
        // Today twice, 3 and 6 days ago, and 7 days ago (outside the week).
        for day in [
            "2026-10-12",
            "2026-10-12",
            "2026-10-09",
            "2026-10-06",
            "2026-10-05",
        ] {
            ledger
                .conn()
                .execute(
                    "INSERT INTO reviews (word_id, at, day, rating, mode, state_before,
                                          stability, difficulty, due)
                     VALUES (?1, 0, ?2, 3, 'recall', 'review', 1.0, 5.0, 0)",
                    rusqlite::params![id, day],
                )
                .unwrap();
        }
        assert_eq!(counts(&ledger, 10).days_practised, 3);
    }
}
