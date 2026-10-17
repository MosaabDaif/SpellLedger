//! The optional 14-day plan: `:plan start`, `:plan stop`, and `:plan` for today's blocks.
//!
//! - **Days count days I practised**, not calendar days. `:plan start` makes today day
//!   1; day N moves on the first time I practise (answer a card or a test word) on a
//!   new day. Missing days skips nothing, and a test day (1, 7, 14) stays until its
//!   test is done, so the tests come after 1, 7 and 14 practised days.
//! - **Each day's pattern:** days 2–6 drill the British-forms packs (the first five),
//!   days 8–12 the spelling-rules packs (the next five), day 13 my most frequent slip,
//!   and days 1, 7 and 14 the test, in place of a pattern block.
//! - **Blocks:** reviews, the pattern, listening (until M7: skipped), writing and
//!   logging errors, each with its minutes: active time in its view (gaps over a minute
//!   don't count), stored per day in `daily`. Counted whether or not a plan runs.
//! - While a plan runs, `new_per_day` is at least [`NEW_PER_DAY`], and the day's pack
//!   comes first among new words after my captures.

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::day;
use crate::packs;

/// How long the plan lasts, in days practised.
pub const DAYS: u32 = 14;
/// The least `new_per_day` while a plan runs.
pub const NEW_PER_DAY: u32 = 15;

/// The plan running now, if there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: i64,
    pub started_at: i64,
}

pub fn running(conn: &Connection) -> rusqlite::Result<Option<Plan>> {
    conn.query_row(
        "SELECT id, started_at FROM plans WHERE stopped_at IS NULL AND finished_at IS NULL
         ORDER BY id DESC LIMIT 1",
        [],
        |r| {
            Ok(Plan {
                id: r.get(0)?,
                started_at: r.get(1)?,
            })
        },
    )
    .optional()
}

/// `:plan start`: today is day 1. `None` if a plan is already running.
pub fn start(conn: &Connection, now: Timestamp, today: Date) -> rusqlite::Result<Option<Plan>> {
    if running(conn)?.is_some() {
        return Ok(None);
    }
    conn.execute(
        "INSERT INTO plans (started_at) VALUES (?1)",
        [now.as_second()],
    )?;
    let plan = Plan {
        id: conn.last_insert_rowid(),
        started_at: now.as_second(),
    };
    conn.execute(
        "INSERT INTO plan_days (plan_id, n, day) VALUES (?1, 1, ?2)",
        params![plan.id, day::key(today)],
    )?;
    Ok(Some(plan))
}

/// `:plan stop`. False if no plan was running.
pub fn stop(conn: &Connection, now: Timestamp) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE plans SET stopped_at = ?1 WHERE stopped_at IS NULL AND finished_at IS NULL",
        [now.as_second()],
    )?;
    Ok(changed > 0)
}

/// Day 14's test is done and its report shown: back to everyday practice.
pub fn finish(conn: &Connection, plan: Plan, now: Timestamp) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE plans SET finished_at = ?2 WHERE id = ?1",
        params![plan.id, now.as_second()],
    )?;
    Ok(())
}

/// Today's plan day: the one recorded for today, else the next one (it begins the first
/// time I practise today). A test day stays until its test is done.
pub fn day(conn: &Connection, plan: Plan, today: Date) -> rusqlite::Result<u32> {
    let (last, on): (u32, String) = conn.query_row(
        "SELECT n, day FROM plan_days WHERE plan_id = ?1 ORDER BY n DESC LIMIT 1",
        [plan.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if on == day::key(today) || last >= DAYS {
        return Ok(last);
    }
    if pattern(last) == Pattern::Test && !test_done(conn, plan, last)? {
        return Ok(last);
    }
    Ok(last + 1)
}

/// I practised today: the first time on a new day, it becomes the plan's next day.
/// Returns today's plan day.
pub fn practised(conn: &Connection, plan: Plan, today: Date) -> rusqlite::Result<u32> {
    let n = day(conn, plan, today)?;
    conn.execute(
        "INSERT OR IGNORE INTO plan_days (plan_id, n, day) VALUES (?1, ?2, ?3)",
        params![plan.id, n, day::key(today)],
    )?;
    Ok(n)
}

/// Whether day `n`'s test is done (a finished run during this plan).
pub fn test_done(conn: &Connection, plan: Plan, n: u32) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions
                        WHERE kind = 'test' AND plan_day = ?2 AND ended_at IS NOT NULL
                          AND started_at >= ?1)",
        params![plan.started_at, n],
        |r| r.get(0),
    )
}

/// What a day's pattern block is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Days 1, 7 and 14.
    Test,
    /// A pack, by slug: days 2–6 and 8–12.
    Pack(String),
    /// Day 13: my most frequent slip.
    TopSlip,
}

pub fn pattern(n: u32) -> Pattern {
    let packs = packs::library().packs;
    let pack = |i: u32| {
        packs
            .get(i as usize)
            .map(|p| Pattern::Pack(p.slug.clone()))
            .unwrap_or(Pattern::TopSlip)
    };
    match n {
        1 | 7 | 14 => Pattern::Test,
        2..=6 => pack(n - 2),
        8..=12 => pack(n - 8 + 5),
        _ => Pattern::TopSlip,
    }
}

/// The day's pack, for the queue's new words.
pub fn pack_of(n: u32) -> Option<String> {
    match pattern(n) {
        Pattern::Pack(slug) => Some(slug),
        _ => None,
    }
}

/// A plan day's block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    Reviews,
    Pattern,
    Listening,
    Writing,
    Log,
}

impl Block {
    pub const ALL: [Block; 5] = [
        Block::Reviews,
        Block::Pattern,
        Block::Listening,
        Block::Writing,
        Block::Log,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Block::Reviews => "reviews",
            Block::Pattern => "pattern of the day",
            Block::Listening => "listening",
            Block::Writing => "writing",
            Block::Log => "log errors",
        }
    }

    /// The block's minutes: (at least, at most). ● at the lower bound.
    pub fn minutes(self) -> (u32, u32) {
        match self {
            Block::Reviews => (15, 20),
            Block::Pattern => (20, 20),
            Block::Listening => (20, 25),
            Block::Writing => (15, 15),
            Block::Log => (5, 10),
        }
    }

    fn column(self) -> &'static str {
        match self {
            Block::Reviews => "secs_reviews",
            Block::Pattern => "secs_pattern",
            Block::Listening => "secs_listening",
            Block::Writing => "secs_writing",
            Block::Log => "secs_log",
        }
    }
}

/// Adds active seconds to a block on `day`.
pub fn add_seconds(conn: &Connection, day: Date, block: Block, secs: u32) -> rusqlite::Result<()> {
    if secs == 0 {
        return Ok(());
    }
    let column = block.column();
    conn.execute(
        &format!(
            "INSERT INTO daily (day, {column}) VALUES (?1, ?2)
             ON CONFLICT (day) DO UPDATE SET {column} = {column} + excluded.{column}"
        ),
        params![day::key(day), secs],
    )?;
    Ok(())
}

/// Seconds spent in each block on `day`, in [`Block::ALL`]'s order.
pub fn seconds(conn: &Connection, day: Date) -> rusqlite::Result<[u32; 5]> {
    Ok(conn
        .query_row(
            "SELECT secs_reviews, secs_pattern, secs_listening, secs_writing, secs_log
             FROM daily WHERE day = ?1",
            [day::key(day)],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
        )
        .optional()?
        .unwrap_or_default())
}

/// Marks a session as part of the plan's day `n`.
pub fn tag_session(conn: &Connection, session_id: i64, n: u32) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE sessions SET plan_day = ?2 WHERE id = ?1",
        params![session_id, n],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::civil::date;

    fn finish_test(conn: &Connection, n: u32) {
        let run = crate::test::start(conn, Timestamp::from_second(10).unwrap(), Some(n)).unwrap();
        crate::test::finish(conn, run, Timestamp::from_second(20).unwrap()).unwrap();
    }

    #[test]
    fn days_count_days_practised_and_wait_for_tests() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        let plan = start(conn, Timestamp::UNIX_EPOCH, date(2026, 10, 1))
            .unwrap()
            .unwrap();
        assert!(
            start(conn, Timestamp::UNIX_EPOCH, date(2026, 10, 1))
                .unwrap()
                .is_none()
        );
        assert_eq!(day(conn, plan, date(2026, 10, 1)).unwrap(), 1);
        // Day 1's test isn't done: the next day is still day 1.
        assert_eq!(practised(conn, plan, date(2026, 10, 2)).unwrap(), 1);
        finish_test(conn, 1);
        // A week away skips nothing: the next day I practise is day 2.
        assert_eq!(day(conn, plan, date(2026, 10, 9)).unwrap(), 2);
        assert_eq!(practised(conn, plan, date(2026, 10, 9)).unwrap(), 2);
        assert_eq!(
            practised(conn, plan, date(2026, 10, 9)).unwrap(),
            2,
            "once a day"
        );
        for (i, d) in (10..=14).enumerate() {
            assert_eq!(
                practised(conn, plan, date(2026, 10, d)).unwrap(),
                3 + i as u32
            );
        }
        assert_eq!(practised(conn, plan, date(2026, 10, 15)).unwrap(), 7);
        assert_eq!(
            practised(conn, plan, date(2026, 10, 16)).unwrap(),
            7,
            "test first"
        );
        finish_test(conn, 7);
        assert_eq!(practised(conn, plan, date(2026, 10, 17)).unwrap(), 8);
    }

    #[test]
    fn each_day_has_its_pattern() {
        let packs = packs::library().packs;
        assert_eq!(pattern(1), Pattern::Test);
        assert_eq!(pattern(2), Pattern::Pack(packs[0].slug.clone()));
        assert_eq!(pattern(6), Pattern::Pack(packs[4].slug.clone()));
        assert_eq!(pattern(7), Pattern::Test);
        assert_eq!(pattern(8), Pattern::Pack(packs[5].slug.clone()));
        assert_eq!(pattern(12), Pattern::Pack(packs[9].slug.clone()));
        assert_eq!(pattern(13), Pattern::TopSlip);
        assert_eq!(pattern(14), Pattern::Test);
    }

    #[test]
    fn block_seconds_add_up_per_day() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        let d = date(2026, 10, 1);
        add_seconds(conn, d, Block::Reviews, 30).unwrap();
        add_seconds(conn, d, Block::Reviews, 45).unwrap();
        add_seconds(conn, d, Block::Log, 5).unwrap();
        assert_eq!(seconds(conn, d).unwrap(), [75, 0, 0, 0, 5]);
        assert_eq!(seconds(conn, date(2026, 10, 2)).unwrap(), [0; 5]);
    }

    #[test]
    fn stop_ends_the_plan() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        assert!(!stop(conn, Timestamp::UNIX_EPOCH).unwrap());
        start(conn, Timestamp::UNIX_EPOCH, date(2026, 10, 1)).unwrap();
        assert!(stop(conn, Timestamp::UNIX_EPOCH).unwrap());
        assert_eq!(running(conn).unwrap(), None);
    }
}
