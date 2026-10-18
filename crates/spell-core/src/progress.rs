//! Overviews of my practice: the numbers behind `:today` and `spell today`.
//!
//! One read-only query layer over what practice already saves (`attempts`, `reviews`,
//! `cards`, `writings`), for a span of days: today, the last 7 or 30 days, or all time.
//! The slips panels (M5) come from here too: the trend of errors per 100 words, the
//! error log's size and fixed words, and the repeat offenders.
//!
//! Every day here is a local day key (`day::key`), never a date computed in SQL, so
//! "today" turns at `day_starts` like everywhere else. The seeded "outline" attempt is
//! left out: it isn't a miss I made.

use jiff::Span as Days;
use jiff::civil::Date;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::day;
use crate::labels::Label;
use crate::practice::record;

/// How far back an overview looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    Day,
    /// Today and the 6 days before.
    Week,
    /// Today and the 29 days before.
    Month,
    /// Since the first thing I did.
    All,
}

impl Span {
    /// Days the span covers; `None` for all time (it starts at my first answer).
    pub fn days(self) -> Option<i64> {
        match self {
            Span::Day => Some(1),
            Span::Week => Some(7),
            Span::Month => Some(30),
            Span::All => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Span::Day => "today",
            Span::Week => "this week",
            Span::Month => "30 days",
            Span::All => "all time",
        }
    }

    /// Tab: the next span, round again.
    pub fn next(self) -> Span {
        match self {
            Span::Day => Span::Week,
            Span::Week => Span::Month,
            Span::Month => Span::All,
            Span::All => Span::Day,
        }
    }
}

/// A word answered in the span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordLine {
    pub headword: String,
    /// Graded misses in the span. 0: right every time it counted.
    pub misses: u32,
    /// My first wrong spelling in the span; `None` for a miss that was giving up
    /// with hints (nothing misspelt).
    pub typed: Option<String>,
    /// That miss's first label.
    pub label: Option<Label>,
}

/// One week of the trend: my writing's words and errors (`writings`), for errors per
/// 100 words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrendWeek {
    /// The week's last day.
    pub to: Date,
    pub words: u32,
    pub errors: u32,
}

impl TrendWeek {
    /// Errors per 100 words; `None` for a week with no writing measured.
    pub fn rate(&self) -> Option<f64> {
        (self.words > 0).then(|| f64::from(self.errors) * 100.0 / f64::from(self.words))
    }
}

/// The error log: every word I've misspelt, and how many are fixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Log {
    pub words: u32,
    pub fixed: u32,
    /// Fixed since the first of this month.
    pub fixed_this_month: u32,
}

/// A word I keep missing: twice or more in the span, and not fixed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offender {
    pub word_id: i64,
    pub headword: String,
    pub misses: u32,
    /// My last wrong spelling of it.
    pub last_wrong: Option<String>,
    pub has_mnemonic: bool,
}

/// One day of the week panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayLine {
    pub day: Date,
    pub reviews: u32,
    pub graded: u32,
    pub right: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub span: Span,
    pub from: Date,
    pub to: Date,
    /// Reviews done in the span.
    pub reviews: u32,
    /// Cards still due now: reviews done + these is what was there to do.
    pub due_left: u32,
    /// New words started in the span, and how many the span allows.
    pub new_started: u32,
    pub new_limit: u32,
    /// Graded answers and how many were right.
    pub graded: u32,
    pub right: u32,
    pub words: Vec<WordLine>,
    /// Labels of the span's misses, most frequent first.
    pub slips: Vec<(Label, u32)>,
    /// The 7 days ending today, oldest first (whatever the span).
    pub week: Vec<DayLine>,
    /// Cards due on each of the next 7 days, today first (overdue ones count on today).
    pub ahead: Vec<(Date, u32)>,
    /// Errors per 100 words, week by week: the last 12 weeks, oldest first (whatever
    /// the span).
    pub trend: Vec<TrendWeek>,
    pub log: Log,
    /// The words I miss most in the span, most first.
    pub offenders: Vec<Offender>,
    /// `:listen` in the span: (words dictated, words right).
    pub dictation: (u32, u32),
}

impl Progress {
    pub fn misses(&self) -> u32 {
        self.graded - self.right
    }
}

/// The overview of `span` ending `today`.
pub fn progress(
    conn: &Connection,
    today: Date,
    span: Span,
    new_per_day: u32,
) -> rusqlite::Result<Progress> {
    let from = match span.days() {
        Some(days) => minus(today, days - 1),
        None => first_day(conn)?.unwrap_or(today).min(today),
    };
    let span_days = (today - from).get_days() as u32 + 1;
    let (f, t) = (day::key(from), day::key(today));
    let count =
        |sql: &str| -> rusqlite::Result<u32> { conn.query_row(sql, params![f, t], |r| r.get(0)) };

    // A new word's first review belongs to the "new" meter, not "reviews": the card
    // was introduced (a word with no review before it that I'd never been given, as
    // the seeded "outline" was, has no introduced day).
    let reviews = count(&format!(
        "SELECT count(*) FROM reviews r WHERE {NOT_FIRST} AND r.day BETWEEN ?1 AND ?2"
    ))?;
    let new_started = count("SELECT count(*) FROM cards WHERE introduced_day BETWEEN ?1 AND ?2")?;
    let graded = count(&format!("SELECT count(*) FROM attempts WHERE {GRADED}"))?;
    let right = count(&format!(
        "SELECT count(*) FROM attempts WHERE {GRADED} AND correct = 1"
    ))?;

    let mut week = Vec::new();
    for n in (0..7).rev() {
        let day = minus(today, n);
        let key = day::key(day);
        let one = |sql: &str| -> rusqlite::Result<u32> {
            conn.query_row(sql, params![key, key], |r| r.get(0))
        };
        week.push(DayLine {
            day,
            reviews: one(&format!(
                "SELECT count(*) FROM reviews r WHERE {NOT_FIRST} AND r.day BETWEEN ?1 AND ?2"
            ))?,
            graded: one(&format!("SELECT count(*) FROM attempts WHERE {GRADED}"))?,
            right: one(&format!(
                "SELECT count(*) FROM attempts WHERE {GRADED} AND correct = 1"
            ))?,
        });
    }

    let mut ahead = vec![(today, record::due_on(conn, today)?)];
    for n in 1..7 {
        let day = minus(today, -n);
        let due: u32 = conn.query_row(
            &format!("SELECT count(*) FROM {LIVE} AND c.due_day = ?1"),
            [day::key(day)],
            |r| r.get(0),
        )?;
        ahead.push((day, due));
    }

    Ok(Progress {
        span,
        from,
        to: today,
        reviews,
        due_left: conn.query_row(
            &format!(
                "SELECT count(*) FROM {LIVE} AND c.due_day <= ?1
                   AND NOT (c.stability IS NULL AND c.introduced_day IS NOT NULL)"
            ),
            [day::key(today)],
            |r| r.get(0),
        )?,
        new_started,
        new_limit: new_per_day * span_days,
        graded,
        right,
        words: words(conn, &f, &t)?,
        slips: slips(conn, &f, &t)?,
        week,
        ahead,
        dictation: crate::dictation::totals(conn, from, today)?,
        trend: trend(conn, today)?,
        log: log(conn, today)?,
        offenders: offenders(conn, &f, &t)?,
    })
}

/// The first day I answered anything, for "all time".
fn first_day(conn: &Connection) -> rusqlite::Result<Option<Date>> {
    let key: Option<String> = conn.query_row(
        "SELECT min(day) FROM attempts WHERE context != 'seed'",
        [],
        |r| r.get(0),
    )?;
    Ok(key.and_then(|k| k.parse().ok()))
}

/// The last 12 weeks of measured writing, oldest first.
fn trend(conn: &Connection, today: Date) -> rusqlite::Result<Vec<TrendWeek>> {
    let mut weeks = Vec::new();
    for n in (0..12).rev() {
        let to = minus(today, 7 * n);
        let from = minus(to, 6);
        let (words, errors): (u32, u32) = conn.query_row(
            "SELECT COALESCE(sum(words), 0), COALESCE(sum(errors), 0) FROM writings
             WHERE ended_at IS NOT NULL AND day BETWEEN ?1 AND ?2",
            params![day::key(from), day::key(to)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        weeks.push(TrendWeek { to, words, errors });
    }
    Ok(weeks)
}

/// The error log's size, and its fixed words (this month's too).
fn log(conn: &Connection, today: Date) -> rusqlite::Result<Log> {
    let month = jiff::civil::date(today.year(), today.month(), 1);
    conn.query_row(
        "SELECT count(*), COALESCE(sum(fixed), 0), COALESCE(sum(fixed_day >= ?1), 0)
         FROM error_log",
        [day::key(month)],
        |r| {
            Ok(Log {
                words: r.get(0)?,
                fixed: r.get(1)?,
                fixed_this_month: r.get(2)?,
            })
        },
    )
}

/// Words missed twice or more in the span and not fixed, most misses first.
fn offenders(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<Offender>> {
    let mut stmt = conn.prepare(
        "SELECT e.word_id, e.headword, count(*) AS n, e.last_wrong, e.has_mnemonic
         FROM attempts a JOIN error_log e ON e.word_id = a.word_id
         WHERE a.graded = 1 AND a.correct = 0 AND a.context != 'seed'
           AND a.day BETWEEN ?1 AND ?2 AND NOT e.fixed
         GROUP BY a.word_id HAVING n >= 2
         ORDER BY n DESC, max(a.at) DESC LIMIT 10",
    )?;
    stmt.query_map(params![from, to], |r| {
        Ok(Offender {
            word_id: r.get(0)?,
            headword: r.get(1)?,
            misses: r.get(2)?,
            last_wrong: r.get(3)?,
            has_mnemonic: r.get(4)?,
        })
    })?
    .collect()
}

/// A review that isn't a new word's first: it had a memory before, or the card was
/// never introduced as new (a word put in the error log, like the seeded outline).
const NOT_FIRST: &str = "(r.stability_before IS NOT NULL
     OR (SELECT c.introduced_day FROM cards c WHERE c.word_id = r.word_id) IS NULL)";

/// Graded attempts in the span (`?1` to `?2`), the seed left out.
const GRADED: &str = "graded = 1 AND context != 'seed' AND day BETWEEN ?1 AND ?2";

/// Cards that can come up: not suspended, word not deleted.
const LIVE: &str = "cards c JOIN words w ON w.id = c.word_id
                    WHERE w.deleted_at IS NULL AND c.suspended = 0";

/// The words answered in the span: misses first (most first), then the latest.
fn words(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<WordLine>> {
    let mut stmt = conn.prepare(
        "SELECT w.headword,
                SUM(a.graded = 1 AND a.correct = 0) AS misses,
                (SELECT m.typed || char(9) || m.target || char(9) || m.labels
                   FROM attempts m
                  WHERE m.word_id = a.word_id AND m.graded = 1 AND m.correct = 0
                    AND m.context != 'seed' AND m.day BETWEEN ?1 AND ?2
                  -- A real misspelling before a give-up with hints.
                  ORDER BY lower(m.typed) = lower(m.target), m.at, m.id LIMIT 1) AS first_miss,
                MAX(a.at) AS last
         FROM attempts a JOIN words w ON w.id = a.word_id
         WHERE a.context != 'seed' AND a.day BETWEEN ?1 AND ?2
         GROUP BY a.word_id
         ORDER BY misses DESC, last DESC",
    )?;
    stmt.query_map(params![from, to], |r| {
        let first_miss: Option<String> = r.get(2)?;
        let (typed, label) = match first_miss
            .as_deref()
            .map(|m| m.splitn(3, '\t').collect::<Vec<_>>())
        {
            Some(parts) if parts.len() == 3 => {
                // Giving up with hints: what I typed was right (in any accepted form).
                let gave_up =
                    crate::grade::grade(parts[0], parts[1], crate::grade::Rules::default())
                        .is_correct();
                let labels: Vec<String> = serde_json::from_str(parts[2]).unwrap_or_default();
                (
                    (!gave_up).then(|| parts[0].to_string()),
                    labels.first().and_then(|k| Label::from_key(k)),
                )
            }
            _ => (None, None),
        };
        Ok(WordLine {
            headword: r.get(0)?,
            misses: r.get(1)?,
            typed,
            label,
        })
    })?
    .collect()
}

/// The span's labels, counted.
fn slips(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<(Label, u32)>> {
    let mut stmt = conn.prepare(
        "SELECT l.value, count(*) AS n FROM attempts a, json_each(a.labels) l
         WHERE a.graded = 1 AND a.correct = 0 AND a.context != 'seed'
           AND a.day BETWEEN ?1 AND ?2
         GROUP BY l.value ORDER BY n DESC, l.value",
    )?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?))
    })?;
    let mut slips = Vec::new();
    for row in rows {
        let (key, n) = row?;
        if let Some(label) = Label::from_key(&key) {
            slips.push((label, n));
        }
    }
    Ok(slips)
}

/// `day` minus `n` days (plus, for a negative `n`).
fn minus(day: Date, n: i64) -> Date {
    day.checked_sub(Days::new().days(n))
        .expect("a date within jiff's range")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::civil::date;

    const TODAY: Date = date(2026, 10, 14);

    struct Fixture {
        ledger: Ledger,
    }

    impl Fixture {
        fn new() -> Fixture {
            Fixture {
                ledger: Ledger::open_in_memory().unwrap(),
            }
        }

        fn word(&self, headword: &str) -> i64 {
            let conn = self.ledger.conn();
            conn.execute(
                "INSERT INTO words (headword, origin, created_at) VALUES (?1, 'builtin', 0)",
                [headword],
            )
            .unwrap();
            let id = conn.last_insert_rowid();
            conn.execute("INSERT INTO cards (word_id) VALUES (?1)", [id])
                .unwrap();
            id
        }

        /// An attempt on `day` at second `at`: what I typed for which word.
        fn attempt(
            &self,
            id: i64,
            day: &str,
            at: i64,
            (typed, target): (&str, &str),
            graded: bool,
            labels: &str,
        ) {
            self.ledger
                .conn()
                .execute(
                    "INSERT INTO attempts (word_id, target, typed, correct, graded, context,
                                           labels, at, day)
                     VALUES (?1, ?2, ?3, ?3 = ?2, ?4, 'practice', ?5, ?6, ?7)",
                    params![id, target, typed, graded, labels, at, day],
                )
                .unwrap();
        }

        fn review(&self, id: i64, day: &str) {
            self.ledger
                .conn()
                .execute(
                    "INSERT INTO reviews (word_id, at, day, rating, mode, elapsed_days, stability,
                                          difficulty, due_day)
                     VALUES (?1, 0, ?2, 3, 'recall', 0, 2, 5, '2026-10-20')",
                    params![id, day],
                )
                .unwrap();
        }

        fn progress(&self, span: Span) -> Progress {
            progress(self.ledger.conn(), TODAY, span, 10).unwrap()
        }
    }

    #[test]
    fn the_day_counts_only_today() {
        let f = Fixture::new();
        let sep = f.word("separate");
        let col = f.word("colour");
        f.attempt(
            sep,
            "2026-10-14",
            10,
            ("seperate", "separate"),
            true,
            r#"["unstressed_vowel","wrong_vowel"]"#,
        );
        f.attempt(sep, "2026-10-14", 20, ("separate", "separate"), false, "[]");
        f.attempt(col, "2026-10-14", 30, ("colour", "colour"), true, "[]");
        f.attempt(
            col,
            "2026-10-12",
            5,
            ("color", "colour"),
            true,
            r#"["americanism"]"#,
        );
        f.review(sep, "2026-10-14");
        f.review(col, "2026-10-14");
        f.review(col, "2026-10-12");

        let p = f.progress(Span::Day);
        assert_eq!((p.reviews, p.graded, p.right, p.misses()), (2, 2, 1, 1));
        assert_eq!(p.new_limit, 10);
        assert_eq!(p.words.len(), 2);
        assert_eq!(p.words[0].headword, "separate", "misses first");
        assert_eq!(p.words[0].typed.as_deref(), Some("seperate"));
        assert_eq!(p.words[0].label, Some(Label::UnstressedVowel));
        assert_eq!(p.words[1].misses, 0);
        assert_eq!(
            p.slips,
            vec![(Label::UnstressedVowel, 1), (Label::WrongVowel, 1)]
        );
    }

    #[test]
    fn the_week_takes_seven_days() {
        let f = Fixture::new();
        let col = f.word("colour");
        f.attempt(
            col,
            "2026-10-12",
            5,
            ("color", "colour"),
            true,
            r#"["americanism"]"#,
        );
        f.attempt(
            col,
            "2026-10-07",
            1,
            ("colr", "colour"),
            true,
            r#"["missing_vowel"]"#,
        );
        f.review(col, "2026-10-12");
        let p = f.progress(Span::Week);
        assert_eq!(p.from, date(2026, 10, 8));
        assert_eq!(
            (p.reviews, p.misses()),
            (1, 1),
            "the 7th day back is outside"
        );
        assert_eq!(p.new_limit, 70);
        assert_eq!(p.words[0].typed.as_deref(), Some("color"));
        assert_eq!(p.week.len(), 7);
        assert_eq!(p.week[4].day, date(2026, 10, 12));
        assert_eq!((p.week[4].reviews, p.week[4].graded), (1, 1));
    }

    #[test]
    fn the_seed_is_not_a_miss() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let calendar = day::Calendar::new(jiff::tz::TimeZone::UTC, day::DEFAULT_DAY_STARTS);
        crate::seed::seed(
            ledger.conn_mut(),
            "2026-10-14T09:00:00Z".parse().unwrap(),
            &calendar,
        )
        .unwrap();
        let p = progress(ledger.conn(), TODAY, Span::Day, 10).unwrap();
        assert_eq!((p.graded, p.misses()), (0, 0));
        assert!(p.words.is_empty() && p.slips.is_empty());
        assert_eq!(p.due_left, 1, "outline is due");
        assert_eq!(p.ahead[0], (TODAY, 1));
    }

    #[test]
    fn ahead_counts_overdue_on_today() {
        let f = Fixture::new();
        for (word, due) in [
            ("a", "2026-10-01"),
            ("b", "2026-10-14"),
            ("c", "2026-10-16"),
            ("d", "2026-10-30"),
        ] {
            let id = f.word(word);
            f.ledger
                .conn()
                .execute(
                    "UPDATE cards SET due_day = ?2 WHERE word_id = ?1",
                    params![id, due],
                )
                .unwrap();
        }
        let p = f.progress(Span::Day);
        let counts: Vec<u32> = p.ahead.iter().map(|(_, n)| *n).collect();
        assert_eq!(counts, vec![2, 0, 1, 0, 0, 0, 0]);
    }

    /// A new word I study and then recall counts on the "new" meter only, never as a
    /// review as well.
    #[test]
    fn new_words_are_not_counted_as_reviews_too() {
        let f = Fixture::new();
        let id = f.word("ephemeral");
        let conn = f.ledger.conn();
        // Studied today: introduced, due today for its Recall.
        conn.execute(
            "UPDATE cards SET introduced_day = '2026-10-14', due_day = '2026-10-14' WHERE word_id = ?1",
            [id],
        )
        .unwrap();
        let p = f.progress(Span::Day);
        assert_eq!(
            (p.reviews, p.due_left, p.new_started),
            (0, 0, 1),
            "not a review waiting"
        );
        // Its first Recall: a review with no memory before it.
        f.review(id, "2026-10-14");
        let p = f.progress(Span::Day);
        assert_eq!((p.reviews, p.new_started), (0, 1), "still only new");
    }

    #[test]
    fn a_real_misspelling_shows_before_a_give_up() {
        let f = Fixture::new();
        let sep = f.word("separate");
        let conn = f.ledger.conn();
        conn.execute(
            "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
             VALUES (?1, 'separate', 'separate', 0, 1, 'practice', 1, '2026-10-14')",
            [sep],
        )
        .unwrap();
        f.attempt(
            sep,
            "2026-10-14",
            2,
            ("seperate", "separate"),
            true,
            r#"["wrong_vowel"]"#,
        );
        let p = f.progress(Span::Day);
        assert_eq!(p.words[0].typed.as_deref(), Some("seperate"));
        assert_eq!(p.words[0].label, Some(Label::WrongVowel));
    }

    #[test]
    fn giving_up_shows_no_spelling() {
        let f = Fixture::new();
        let sep = f.word("separate");
        // Graded, wrong, but typed right: hints gave it away.
        f.ledger
            .conn()
            .execute(
                "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                 VALUES (?1, 'separate', 'separate', 0, 1, 'practice', 1, '2026-10-14')",
                [sep],
            )
            .unwrap();
        let p = f.progress(Span::Day);
        assert_eq!(p.words[0].misses, 1);
        assert_eq!(p.words[0].typed, None);
    }
    #[test]
    fn spans_cycle_and_all_time_starts_at_my_first_answer() {
        assert_eq!(Span::Day.next().next().next().next(), Span::Day);
        let f = Fixture::new();
        let col = f.word("colour");
        f.attempt(
            col,
            "2026-09-01",
            1,
            ("color", "colour"),
            true,
            r#"["americanism"]"#,
        );
        f.attempt(
            col,
            "2026-10-01",
            2,
            ("color", "colour"),
            true,
            r#"["americanism"]"#,
        );
        let month = f.progress(Span::Month);
        assert_eq!(month.from, date(2026, 9, 15));
        assert_eq!(month.misses(), 1);
        let all = f.progress(Span::All);
        assert_eq!(all.from, date(2026, 9, 1));
        assert_eq!(all.misses(), 2);
        assert_eq!(all.new_limit, 10 * 44, "new words allowed over 44 days");
    }

    #[test]
    fn the_trend_is_errors_per_100_words_by_week() {
        let f = Fixture::new();
        let conn = f.ledger.conn();
        for (day, words, errors) in [
            ("2026-10-14", 200, 4),
            ("2026-10-10", 100, 3),
            ("2026-09-20", 50, 5),
        ] {
            conn.execute(
                "INSERT INTO writings (kind, words, errors, started_at, ended_at, day)
                 VALUES ('check', ?1, ?2, 0, 1, ?3)",
                params![words, errors, day],
            )
            .unwrap();
        }
        // Unfinished: not measured.
        conn.execute(
            "INSERT INTO writings (kind, words, errors, started_at, day)
             VALUES ('check', 1000, 1000, 0, '2026-10-14')",
            [],
        )
        .unwrap();
        let p = f.progress(Span::Day);
        assert_eq!(p.trend.len(), 12);
        let this_week = p.trend[11];
        assert_eq!(
            (this_week.to, this_week.words, this_week.errors),
            (TODAY, 300, 7)
        );
        assert!((this_week.rate().unwrap() - 7.0 / 3.0).abs() < 1e-9);
        assert_eq!(p.trend[8].rate(), Some(10.0), "the week ending 23 Sep");
        assert_eq!(p.trend[0].rate(), None, "nothing measured");
    }

    #[test]
    fn the_log_and_the_repeat_offenders() {
        let f = Fixture::new();
        let sep = f.word("separate");
        let rhy = f.word("rhythm");
        let fixed = f.word("definitely");
        for at in 1..=3 {
            f.attempt(sep, "2026-10-12", at, ("seperate", "separate"), true, "[]");
        }
        f.attempt(rhy, "2026-10-13", 10, ("rythm", "rhythm"), true, "[]");
        f.attempt(rhy, "2026-10-13", 11, ("rhythm", "rhythm"), true, "[]");
        f.attempt(rhy, "2026-10-14", 12, ("rythym", "rhythm"), true, "[]");
        f.attempt(
            fixed,
            "2026-10-01",
            20,
            ("definately", "definitely"),
            true,
            "[]",
        );
        f.attempt(
            fixed,
            "2026-10-01",
            21,
            ("definately", "definitely"),
            true,
            "[]",
        );
        f.ledger
            .conn()
            .execute(
                "UPDATE cards SET fixed_day = '2026-10-05' WHERE word_id = ?1",
                [fixed],
            )
            .unwrap();
        f.ledger
            .conn()
            .execute(
                "UPDATE words SET mnemonic = 'rhythm has your two hips' WHERE id = ?1",
                [rhy],
            )
            .unwrap();
        let p = f.progress(Span::Month);
        assert_eq!(
            p.log,
            Log {
                words: 3,
                fixed: 1,
                fixed_this_month: 1
            }
        );
        let names: Vec<(&str, u32)> = p
            .offenders
            .iter()
            .map(|o| (o.headword.as_str(), o.misses))
            .collect();
        assert_eq!(
            names,
            [("separate", 3), ("rhythm", 2)],
            "a fixed word drops out"
        );
        assert_eq!(p.offenders[1].last_wrong.as_deref(), Some("rythym"));
        assert!(p.offenders[1].has_mnemonic);
        assert!(
            f.progress(Span::Day).offenders.is_empty(),
            "one miss today: no repeat"
        );
    }
    /// A fake clock across the end of September: a word fixed on the last day of a month
    /// counts as fixed in that month only, and a miss the next month unfixes it.
    #[test]
    fn fixed_this_month_turns_with_the_month() {
        use crate::practice::record::{Caught, Judge, Slip, log_correct_try, log_slip};
        use crate::scheduler::Scheduler;

        let mut f = Fixture::new();
        let id = f.word("separate");
        let calendar = day::Calendar::new(jiff::tz::TimeZone::UTC, day::DEFAULT_DAY_STARTS);
        let scheduler = Scheduler::new(0.9);
        let judge = |at: &str| Judge {
            now: at.parse().unwrap(),
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: crate::options::Spelling::Ise,
            lexicon: None,
        };
        let slip = |f: &mut Fixture, at: &str| {
            let slip = Slip {
                target: "separate",
                typed: "seperate",
                caught: Caught::Check,
                writing_id: None,
            };
            log_slip(f.ledger.conn_mut(), slip, judge(at)).unwrap();
        };
        let log_on =
            |f: &Fixture, today: Date| progress(f.ledger.conn(), today, Span::Day, 10).unwrap().log;

        // A miss in September, then a stability FSRS would reach after weeks of reviews.
        slip(&mut f, "2026-09-10T10:00:00Z");
        f.ledger
            .conn()
            .execute("UPDATE cards SET stability = 45 WHERE word_id = ?1", [id])
            .unwrap();
        for at in ["2026-09-29T10:00:00Z", "2026-09-30T10:00:00Z"] {
            log_correct_try(f.ledger.conn(), "separate", judge(at)).unwrap();
        }
        assert_eq!(
            log_on(&f, date(2026, 9, 30)).fixed,
            0,
            "two right: not fixed yet"
        );
        // The third right one at 02:00 on 1 October: before 04:00, still 30 September.
        log_correct_try(f.ledger.conn(), "separate", judge("2026-10-01T02:00:00Z")).unwrap();
        let fixed_day: Option<String> = f
            .ledger
            .conn()
            .query_row(
                "SELECT fixed_day FROM cards WHERE word_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fixed_day.as_deref(), Some("2026-09-30"));

        let september = log_on(&f, date(2026, 9, 30));
        assert_eq!((september.fixed, september.fixed_this_month), (1, 1));
        let october = log_on(&f, date(2026, 10, 1));
        assert_eq!(
            (october.fixed, october.fixed_this_month),
            (1, 0),
            "still fixed, but it became fixed last month"
        );

        // A miss in October: not fixed any more, in any month.
        slip(&mut f, "2026-10-05T10:00:00Z");
        let after = log_on(&f, date(2026, 10, 5));
        assert_eq!(
            (after.words, after.fixed, after.fixed_this_month),
            (1, 0, 0)
        );
    }
}
