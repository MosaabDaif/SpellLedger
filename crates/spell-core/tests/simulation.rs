//! Sixty days of practice on a fake clock: one session a day, as I'd use it, driven
//! through the real queue, session and saving code. Three ways of answering: always
//! right, always wrong, and right about 85% of the time.
//!
//! It checks that intervals grow, that a lapse comes back the next day, and that a
//! day's reviews never exceed `session_size`. To read the day-by-day tables:
//!
//! ```sh
//! cargo test -p spell-core --test simulation -- --nocapture
//! ```

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use spell_core::day::{self, Calendar};
use spell_core::db::Ledger;
use spell_core::options::Spelling;
use spell_core::practice::{Mode, Selection, Session, card, queue, record};
use spell_core::scheduler::Scheduler;
use spell_core::seed;

const DAYS: i64 = 60;
const SESSION_SIZE: u32 = 20;
const NEW_PER_DAY: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pattern {
    AllRight,
    AllWrong,
    /// Right about 85% of the time, decided by a hash so every run is the same.
    MostlyRight,
}

impl Pattern {
    fn right(self, day: i64, word_id: i64, attempt: usize) -> bool {
        match self {
            Pattern::AllRight => true,
            Pattern::AllWrong => false,
            Pattern::MostlyRight => mix(day, word_id, attempt) % 100 < 85,
        }
    }
}

/// A small, fixed hash (splitmix64), so the 85% run is deterministic.
fn mix(day: i64, word_id: i64, attempt: usize) -> u64 {
    let mut x = (day as u64) << 40 ^ (word_id as u64) << 8 ^ attempt as u64;
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// What one day looked like.
#[derive(Debug, Default)]
struct DayStats {
    /// Cards due when the session started.
    due: u32,
    shown: usize,
    new: u32,
    reviews: u32,
    again: u32,
    /// Mean interval set by the day's reviews, in days.
    mean_interval: f64,
}

struct Run {
    ledger: Ledger,
    days: Vec<DayStats>,
}

fn start() -> Date {
    jiff::civil::date(2026, 11, 2)
}

/// 10:00 UTC on day `n` of the run.
fn at(n: i64) -> Timestamp {
    let date = start().checked_add(Span::new().days(n)).unwrap();
    date.at(10, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn simulate(pattern: Pattern) -> Run {
    let calendar = Calendar::new(TimeZone::UTC, day::DEFAULT_DAY_STARTS);
    let scheduler = Scheduler::new(0.90);
    let mut ledger = Ledger::open_in_memory().unwrap();
    seed::seed(ledger.conn_mut(), at(0), &calendar).unwrap();
    let limits = queue::Limits {
        session_size: SESSION_SIZE,
        new_per_day: NEW_PER_DAY,
        plan_pack: None,
    };
    let mut days = Vec::new();
    for n in 0..DAYS {
        let now = at(n);
        let today = calendar.day_of(now);
        let due = record::due_on(ledger.conn(), today).unwrap();
        let batch = queue::build(
            ledger.conn(),
            today,
            limits,
            &Selection::Daily,
            &HashSet::new(),
        )
        .unwrap();
        let mut session = Session::new();
        session.start_batch(&batch.words);
        let mut shown = 0;
        let mut attempts: HashMap<i64, usize> = HashMap::new();
        while let Some(show) = session.next_show() {
            shown += 1;
            let c = card::load(ledger.conn(), show.word_id).unwrap().unwrap();
            let mode = show.mode(card::mode_of(ledger.conn(), show.word_id, None).unwrap());
            let tries = attempts.entry(show.word_id).or_default();
            *tries += 1;
            // Study is a copy of a word on screen: always right.
            let right = mode == Mode::Study || pattern.right(n, show.word_id, *tries);
            let typed = if right {
                c.headword.clone()
            } else {
                // A plausible slip: the last letter missing.
                c.headword
                    .chars()
                    .take(c.headword.chars().count() - 1)
                    .collect()
            };
            let judge = record::Judge {
                now,
                calendar: &calendar,
                scheduler: &scheduler,
                spelling: Spelling::Ise,
                lexicon: None,
            };
            let answer = record::Answer {
                session_id: None,
                word_id: show.word_id,
                typed: &typed,
                mode,
                hints: 0,
            };
            let out = record::answer(ledger.conn_mut(), answer, judge).unwrap();
            let miss = (!right).then_some(typed.as_str());
            session.answered(show, mode, out.correct, &c.headword, miss);
        }
        days.push(DayStats {
            due,
            ..day_stats(&ledger, today, shown)
        });
    }
    Run { ledger, days }
}

fn day_stats(ledger: &Ledger, today: Date, shown: usize) -> DayStats {
    let conn = ledger.conn();
    let key = day::key(today);
    let count = |sql: &str| -> u32 { conn.query_row(sql, [&key], |r| r.get(0)).unwrap() };
    let mean_interval: Option<f64> = conn
        .query_row(
            "SELECT avg(julianday(due_day) - julianday(day)) FROM reviews WHERE day = ?1",
            [&key],
            |r| r.get(0),
        )
        .unwrap();
    DayStats {
        due: 0,
        shown,
        new: count("SELECT count(*) FROM cards WHERE introduced_day = ?1"),
        reviews: count("SELECT count(*) FROM reviews WHERE day = ?1"),
        again: count("SELECT count(*) FROM reviews WHERE day = ?1 AND rating = 1"),
        mean_interval: mean_interval.unwrap_or(0.0),
    }
}

/// The table `--nocapture` prints: every day for the first week, then weekly.
fn print_table(pattern: Pattern, run: &Run) {
    println!("\n{pattern:?}");
    println!("  day  due  shown  new  reviews  again  mean interval");
    for (n, d) in run.days.iter().enumerate() {
        if n < 7 || n % 7 == 0 || n + 1 == run.days.len() {
            println!(
                "  {:>3}  {:>3}  {:>5}  {:>3}  {:>7}  {:>5}  {:>13.1}",
                n + 1,
                d.due,
                d.shown,
                d.new,
                d.reviews,
                d.again,
                d.mean_interval,
            );
        }
    }
}

/// (word, day, rating, interval) for every review, in order.
fn reviews(run: &Run) -> Vec<(i64, Date, u8, i64)> {
    let mut stmt = run
        .ledger
        .conn()
        .prepare(
            "SELECT word_id, day, rating, CAST(julianday(due_day) - julianday(day) AS INTEGER)
             FROM reviews ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        let day: String = r.get(1)?;
        Ok((r.get(0)?, day.parse().unwrap(), r.get(2)?, r.get(3)?))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

/// Checks that hold whatever I answer.
fn check_common(run: &Run) {
    for (n, d) in run.days.iter().enumerate() {
        assert!(
            d.reviews <= SESSION_SIZE,
            "day {}: {} reviews, more than a session",
            n + 1,
            d.reviews
        );
        assert!(d.new <= NEW_PER_DAY, "day {}: {} new words", n + 1, d.new);
        assert!(d.shown > 0, "day {}: an empty session", n + 1);
        // The backlog is worked down a session a day: every due card is reviewed,
        // up to session_size.
        assert!(
            d.reviews >= d.due.min(SESSION_SIZE),
            "day {}: {} due but only {} reviewed",
            n + 1,
            d.due,
            d.reviews
        );
    }
    for (_, _, rating, interval) in reviews(run) {
        assert!(interval >= 1, "intervals are at least a day");
        if rating == 1 {
            assert_eq!(interval, 1, "a lapse is due the next day");
        }
    }
}

/// Every miss before the last day is reviewed again the next day.
fn check_lapses_come_back(run: &Run) {
    let all = reviews(run);
    let reviewed: HashSet<(i64, Date)> = all.iter().map(|(w, d, _, _)| (*w, *d)).collect();
    let last_day = start().checked_add(Span::new().days(DAYS - 1)).unwrap();
    let lapses: Vec<&(i64, Date, u8, i64)> = all
        .iter()
        .filter(|(_, d, rating, _)| *rating == 1 && *d < last_day)
        .collect();
    assert!(!lapses.is_empty(), "there are misses to check");
    for (word, day, _, _) in lapses {
        assert!(
            reviewed.contains(&(*word, day.tomorrow().unwrap())),
            "word {word}, missed on {day}, is reviewed the next day"
        );
    }
}

#[test]
fn always_right_intervals_grow() {
    let run = simulate(Pattern::AllRight);
    print_table(Pattern::AllRight, &run);
    check_common(&run);
    let mut by_word: HashMap<i64, Vec<i64>> = HashMap::new();
    for (word, _, rating, interval) in reviews(&run) {
        assert_ne!(rating, 1, "nothing lapses when every answer is right");
        by_word.entry(word).or_default().push(interval);
    }
    for (word, intervals) in &by_word {
        assert!(
            intervals.windows(2).all(|w| w[1] >= w[0]),
            "word {word}: intervals never shrink: {intervals:?}"
        );
    }
    let longest = by_word.values().flatten().max().unwrap();
    assert!(
        *longest >= 60,
        "after 60 days some interval passes two months: {longest}"
    );
    // All 229 built-in words get introduced, 10 a day, while sessions have room.
    let introduced: u32 = run.days.iter().map(|d| d.new).sum();
    assert_eq!(
        introduced as usize,
        spell_core::packs::library().words.len()
    );
}

#[test]
fn always_wrong_misses_come_back_daily_and_new_words_wait() {
    let run = simulate(Pattern::AllWrong);
    print_table(Pattern::AllWrong, &run);
    check_common(&run);
    check_lapses_come_back(&run);
    for (_, _, rating, _) in reviews(&run) {
        assert_eq!(rating, 1, "every answer is a miss");
    }
    // Once the misses fill a session, no new words join them: the queue stays
    // one session long instead of growing.
    let first_full = run.days.iter().position(|d| d.due >= SESSION_SIZE).unwrap();
    assert!(run.days[first_full..].iter().all(|d| d.new == 0));
    assert!(run.days.iter().all(|d| d.due <= SESSION_SIZE));
}

#[test]
fn mostly_right_misses_come_back_the_next_day() {
    let run = simulate(Pattern::MostlyRight);
    print_table(Pattern::MostlyRight, &run);
    check_common(&run);
    check_lapses_come_back(&run);
    let all = reviews(&run);
    let again = all.iter().filter(|r| r.2 == 1).count() as f64 / all.len() as f64;
    assert!((0.05..0.30).contains(&again), "share of misses: {again:.2}");
}
