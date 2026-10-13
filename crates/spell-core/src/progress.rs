//! Overviews of my practice: the numbers behind `:today` and `spell today`.
//!
//! One read-only query layer over what practice already saves (`attempts`, `reviews`,
//! `cards`), for a span of days: today, or the last 7 days. M5's slips view extends
//! the same [`Progress`] with longer spans (30 days, all time) and more panels.
//!
//! Every day here is a local day key (`day::key`), never a date computed in SQL, so
//! "today" turns at `day_starts` like everywhere else. The seeded "outline" attempt is
//! left out: it isn't a miss I made.

use jiff::Span as Days;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::day;
use crate::labels::Label;
use crate::practice::record;

/// How far back an overview looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Day,
    /// Today and the 6 days before.
    Week,
}

impl Span {
    pub fn days(self) -> i64 {
        match self {
            Span::Day => 1,
            Span::Week => 7,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Span::Day => "today",
            Span::Week => "this week",
        }
    }

    /// Tab: the other span.
    pub fn next(self) -> Span {
        match self {
            Span::Day => Span::Week,
            Span::Week => Span::Day,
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
    let from = minus(today, span.days() - 1);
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
        new_limit: new_per_day * span.days() as u32,
        graded,
        right,
        words: words(conn, &f, &t)?,
        slips: slips(conn, &f, &t)?,
        week,
        ahead,
    })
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
}
