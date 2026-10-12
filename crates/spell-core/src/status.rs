//! The numbers in the statusline: due cards, new words left today, today's misses,
//! and days practised in the last week.

use jiff::{Span, Timestamp, tz::TimeZone};
use rusqlite::{Connection, named_params};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub due: u32,
    pub new_left: u32,
    pub misses_today: u32,
    /// Distinct days with at least one review, today and the 6 days before (`5/7d`).
    pub days_practised: u32,
}

/// The start of the local day containing `now`, and the start of the next day.
///
/// Uses calendar days in `tz`, so a 23- or 25-hour day around a clock change still
/// counts as one day.
pub fn day_bounds(now: Timestamp, tz: &TimeZone) -> (Timestamp, Timestamp) {
    // jiff only fails here for dates near year 9999, which a real clock never reports.
    let today = now
        .to_zoned(tz.clone())
        .start_of_day()
        .expect("clock within jiff's range");
    let tomorrow = today
        .tomorrow()
        .and_then(|t| t.start_of_day())
        .expect("clock within jiff's range");
    (today.timestamp(), tomorrow.timestamp())
}

/// Counts for the statusline at `now`.
///
/// `new_per_day` is the effective limit (the caller raises it while a plan runs).
/// Review cards are due for the whole of their due day; learning steps are minutes
/// long, so those are due only once their time has passed.
pub fn status_counts(
    conn: &Connection,
    now: Timestamp,
    tz: &TimeZone,
    new_per_day: u32,
) -> rusqlite::Result<StatusCounts> {
    let (today, tomorrow) = day_bounds(now, tz);
    let count = |sql: &str, params: &[(&str, &dyn rusqlite::ToSql)]| -> rusqlite::Result<u32> {
        conn.query_row(sql, params, |row| row.get(0))
    };

    let due = count(
        "SELECT count(*) FROM cards
         WHERE suspended = 0
           AND ((state = 'review' AND due < :tomorrow)
             OR (state IN ('learning', 'relearning') AND due <= :now))",
        named_params! { ":tomorrow": tomorrow.as_second(), ":now": now.as_second() },
    )?;
    let new_available = count(
        "SELECT count(*) FROM cards WHERE suspended = 0 AND state = 'new'",
        &[],
    )?;
    let introduced_today = count(
        "SELECT count(*) FROM cards WHERE introduced_at >= :today",
        named_params! { ":today": today.as_second() },
    )?;
    let misses_today = count(
        "SELECT count(*) FROM attempts WHERE correct = 0 AND counted = 1 AND at >= :today",
        named_params! { ":today": today.as_second() },
    )?;

    Ok(StatusCounts {
        due,
        new_left: new_available.min(new_per_day.saturating_sub(introduced_today)),
        misses_today,
        days_practised: days_practised(conn, now, tz)?,
    })
}

/// Distinct local days with a review, over today and the 6 days before it.
fn days_practised(conn: &Connection, now: Timestamp, tz: &TimeZone) -> rusqlite::Result<u32> {
    let today = now
        .to_zoned(tz.clone())
        .start_of_day()
        .expect("clock within jiff's range");
    let week_start = today
        .checked_sub(Span::new().days(6))
        .expect("clock within jiff's range");

    let mut stmt = conn.prepare("SELECT at FROM reviews WHERE at >= ?1")?;
    let mut days = std::collections::BTreeSet::new();
    for at in stmt.query_map([week_start.timestamp().as_second()], |row| {
        row.get::<_, i64>(0)
    })? {
        // Reviews written by a later clock (a bad timestamp) can't break the count.
        if let Ok(ts) = Timestamp::from_second(at?) {
            days.insert(ts.to_zoned(tz.clone()).date());
        }
    }
    Ok(days.len().min(7) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;

    const HOUR: i64 = 3600;
    const DAY: i64 = 24 * HOUR;

    /// 2026-10-12 10:00 UTC.
    fn noon_ish() -> Timestamp {
        "2026-10-12T10:00:00Z".parse().unwrap()
    }

    fn insert_card(
        ledger: &Ledger,
        word: &str,
        state: &str,
        due: Option<i64>,
        introduced_at: Option<i64>,
    ) {
        let conn = ledger.conn();
        conn.execute(
            "INSERT INTO words (headword, origin, created_at) VALUES (?1, 'builtin', 0)",
            [word],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cards (word_id, state, due, introduced_at) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![conn.last_insert_rowid(), state, due, introduced_at],
        )
        .unwrap();
    }

    #[test]
    fn day_bounds_follow_the_local_calendar() {
        // A POSIX rule for UK time, so the test doesn't need a tz database
        // (the Nix build sandbox has none).
        let tz = TimeZone::posix("GMT0BST,M3.5.0/1,M10.5.0").unwrap();
        // 2026-10-25 is the day the UK clocks go back: 25 hours long.
        let now: Timestamp = "2026-10-25T12:00:00Z".parse().unwrap();
        let (start, end) = day_bounds(now, &tz);
        assert_eq!(end.as_second() - start.as_second(), 25 * HOUR);
    }

    #[test]
    fn empty_ledger_counts_nothing() {
        let ledger = Ledger::open_in_memory().unwrap();
        let counts = status_counts(ledger.conn(), noon_ish(), &TimeZone::UTC, 10).unwrap();
        assert_eq!(counts, StatusCounts::default());
    }

    #[test]
    fn reviews_are_due_all_day_but_learning_steps_only_when_reached() {
        let ledger = Ledger::open_in_memory().unwrap();
        let now = noon_ish().as_second();
        insert_card(&ledger, "a", "review", Some(now + 6 * HOUR), None); // later today
        insert_card(&ledger, "b", "review", Some(now + DAY), None); // tomorrow
        insert_card(&ledger, "c", "learning", Some(now - 60), None); // step passed
        insert_card(&ledger, "d", "relearning", Some(now + 600), None); // in 10 minutes
        let counts = status_counts(ledger.conn(), noon_ish(), &TimeZone::UTC, 10).unwrap();
        assert_eq!(counts.due, 2);
    }

    #[test]
    fn new_left_respects_the_daily_limit() {
        let ledger = Ledger::open_in_memory().unwrap();
        let now = noon_ish().as_second();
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
        let counts = status_counts(ledger.conn(), noon_ish(), &TimeZone::UTC, 4).unwrap();
        assert_eq!(counts.new_left, 1, "limit 4, 3 already introduced today");
        let counts = status_counts(ledger.conn(), noon_ish(), &TimeZone::UTC, 10).unwrap();
        assert_eq!(counts.new_left, 5, "only 5 new cards exist");
    }

    #[test]
    fn misses_and_days_practised() {
        let ledger = Ledger::open_in_memory().unwrap();
        insert_card(&ledger, "weird", "review", Some(0), None);
        let now = noon_ish().as_second();
        let conn = ledger.conn();
        for (correct, counted, at) in [
            (0, 1, now - HOUR),
            (0, 0, now - HOUR),
            (1, 1, now),
            (0, 1, now - DAY),
        ] {
            conn.execute(
                "INSERT INTO attempts (word_id, target, typed, correct, context, counted, at)
                 VALUES (1, 'weird', 'wierd', ?1, 'practice', ?2, ?3)",
                rusqlite::params![correct, counted, at],
            )
            .unwrap();
        }
        // Reviews today (twice), 3 days ago, 6 days ago, and 7 days ago (outside the week).
        for at in [now, now - HOUR, now - 3 * DAY, now - 6 * DAY, now - 7 * DAY] {
            conn.execute(
                "INSERT INTO reviews (word_id, at, rating, state_before, stability, difficulty, due, mode)
                 VALUES (1, ?1, 3, 'review', 1.0, 5.0, ?1, 'recall')",
                [at],
            )
            .unwrap();
        }
        let counts = status_counts(conn, noon_ish(), &TimeZone::UTC, 10).unwrap();
        assert_eq!(
            counts.misses_today, 1,
            "uncounted and yesterday's misses excluded"
        );
        assert_eq!(counts.days_practised, 3);
    }
}
