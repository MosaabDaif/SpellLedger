//! Which words a session shows, and in what order.
//!
//! The daily queue, in tiers:
//! 1. Due words from my error log that aren't fixed yet.
//! 2. Other due words.
//! 3. New words, up to what's left of `new_per_day`: my captures, then the built-in
//!    packs in order.
//!
//! Within a tier, the lowest recall probability comes first. With a fixed decay, FSRS
//! recall probability falls steadily as (days since the review) / stability grows, so
//! sorting by that ratio, largest first, is the same order without computing a power
//! (which the bundled SQLite can't do anyway). A card that has never been reviewed
//! sorts first.
//!
//! A batch is at most `session_size` words. After a long break that means the backlog
//! spreads over the next few days instead of arriving at once.
//!
//! When nothing is due and today's new words are used up (coming back later the same
//! day), the batch is more new words, beyond `new_per_day`: FSRS has nothing to review
//! before tomorrow, and repeating words just done would only look like forgetting.
//! Only when no new words are left at all is it my weakest words. Never an empty
//! screen.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::day;
use crate::packs;

/// What to practise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Selection {
    /// Due words, then new ones: plain `spell`.
    Daily,
    /// One pack, by slug (`:practice our-re`). Not limited by `new_per_day`.
    Pack(String),
    /// The words I captured in a time span, oldest first: `:practice new` passes
    /// today's bounds. Not limited by `new_per_day`.
    Captured { from: i64, to: i64 },
    /// Just these words, now: `spell learn`. Not limited by `new_per_day`.
    Words(Vec<i64>),
    /// A slip label (`Enter` on it in the slips panel), by key: the words my error log
    /// has with it, most missed first, then its pack's. Not limited by `new_per_day`.
    Label(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits<'a> {
    pub session_size: u32,
    pub new_per_day: u32,
    /// The 14-day plan's pack for today: its words come first among new ones, after
    /// my captures.
    pub plan_pack: Option<&'a str>,
}

/// How a batch was filled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fill {
    /// Due words, then new ones within the day's limit (or a pack, or captures).
    #[default]
    Normal,
    /// Nothing was due and today's new words were used up: more new words, beyond
    /// the limit.
    MoreNew,
    /// Nothing due and no new words left at all: the weakest words.
    Weakest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub words: Vec<i64>,
    pub fill: Fill,
}

/// A candidate card and what it sorts by.
struct Candidate {
    word_id: i64,
    /// Days since the last review divided by stability; infinite if never reviewed.
    urgency: f64,
    /// In the error log and not fixed.
    unfixed: bool,
    due: bool,
}

/// Builds the next batch. `seen` are the words this session has already shown: pressing
/// Enter after the summary doesn't repeat them, unless the weakest words are all
/// that's left (that extra practice isn't rated, as each word has had its review).
pub fn build(
    conn: &Connection,
    today: Date,
    limits: Limits,
    selection: &Selection,
    seen: &HashSet<i64>,
) -> rusqlite::Result<Batch> {
    let size = limits.session_size as usize;
    let pack = match selection {
        Selection::Daily => None,
        Selection::Pack(slug) => Some(slug.as_str()),
        Selection::Captured { from, to } => {
            return Ok(Batch {
                words: captured(conn, *from, *to)?
                    .into_iter()
                    .filter(|id| !seen.contains(id))
                    .take(size)
                    .collect(),
                fill: Fill::Normal,
            });
        }
        Selection::Label(key) => return label_batch(conn, today, limits, key, seen),
        Selection::Words(ids) => {
            return Ok(Batch {
                words: ids
                    .iter()
                    .copied()
                    .filter(|id| !seen.contains(id))
                    .take(size)
                    .collect(),
                fill: Fill::Normal,
            });
        }
    };
    let all = candidates(conn, today, pack)?;
    let mut cards: Vec<&Candidate> = all.iter().filter(|c| !seen.contains(&c.word_id)).collect();
    cards.sort_by(|a, b| {
        b.unfixed
            .cmp(&a.unfixed)
            .then(b.urgency.partial_cmp(&a.urgency).unwrap_or(Ordering::Equal))
    });

    let mut words: Vec<i64> = cards
        .iter()
        .filter(|c| c.due)
        .map(|c| c.word_id)
        .take(size)
        .collect();
    let new_allowed = match selection {
        Selection::Daily => new_left(conn, today, limits.new_per_day)?,
        Selection::Pack(_)
        | Selection::Captured { .. }
        | Selection::Words(_)
        | Selection::Label(_) => size,
    };
    let room = size.saturating_sub(words.len()).min(new_allowed);
    let unseen_new: Vec<i64> = new_words(conn, pack, limits.plan_pack)?
        .into_iter()
        .filter(|id| !seen.contains(id))
        .collect();
    words.extend(unseen_new.iter().copied().take(room));

    match selection {
        // A pack drill fills up with the pack's other words, weakest first.
        Selection::Pack(_)
        | Selection::Captured { .. }
        | Selection::Words(_)
        | Selection::Label(_) => {
            let room = size.saturating_sub(words.len());
            words.extend(
                cards
                    .iter()
                    .filter(|c| !c.due)
                    .map(|c| c.word_id)
                    .take(room),
            );
            Ok(Batch {
                words,
                fill: Fill::Normal,
            })
        }
        // Nothing due and the limit used: more new words, beyond it.
        Selection::Daily if words.is_empty() && !unseen_new.is_empty() => Ok(Batch {
            words: unseen_new.into_iter().take(size).collect(),
            fill: Fill::MoreNew,
        }),
        Selection::Daily if words.is_empty() => {
            let mut weakest: Vec<&Candidate> = if cards.is_empty() {
                all.iter().collect()
            } else {
                cards
            };
            weakest.sort_by(|a, b| b.urgency.partial_cmp(&a.urgency).unwrap_or(Ordering::Equal));
            Ok(Batch {
                words: weakest.iter().map(|c| c.word_id).take(size).collect(),
                fill: Fill::Weakest,
            })
        }
        Selection::Daily => Ok(Batch {
            words,
            fill: Fill::Normal,
        }),
    }
}

/// Words captured from `from` (inclusive) to `to` (exclusive), oldest first.
pub fn captured(conn: &Connection, from: i64, to: i64) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT w.id FROM words w JOIN cards c ON c.word_id = w.id
         WHERE w.deleted_at IS NULL AND c.suspended = 0
           AND w.captured_at >= ?1 AND w.captured_at < ?2
         ORDER BY w.captured_at, w.id",
    )?;
    stmt.query_map(params![from, to], |r| r.get(0))?.collect()
}

/// A label's drill: my own slips with it first (not fixed before fixed, most misses
/// first), then the pack that teaches it, as `:practice <pack>` would choose them.
fn label_batch(
    conn: &Connection,
    today: Date,
    limits: Limits,
    key: &str,
    seen: &HashSet<i64>,
) -> rusqlite::Result<Batch> {
    let size = limits.session_size as usize;
    let mut stmt = conn.prepare(
        "SELECT a.word_id FROM attempts a, json_each(a.labels) l
         JOIN error_log e ON e.word_id = a.word_id
         JOIN cards c ON c.word_id = a.word_id
         WHERE l.value = ?1 AND a.graded = 1 AND a.correct = 0 AND c.suspended = 0
         GROUP BY a.word_id
         ORDER BY e.fixed, e.misses DESC, max(a.at) DESC",
    )?;
    let mut words: Vec<i64> = stmt
        .query_map([key], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?
        .into_iter()
        .filter(|id| !seen.contains(id))
        .take(size)
        .collect();
    if let Some(label) = crate::labels::Label::from_key(key) {
        let mut skip = seen.clone();
        skip.extend(&words);
        let pack = Selection::Pack(label.info().pack.to_string());
        let more = build(conn, today, limits, &pack, &skip)?.words;
        words.extend(more.into_iter().take(size.saturating_sub(words.len())));
    }
    Ok(Batch {
        words,
        fill: Fill::Normal,
    })
}

/// New words I may still start today: `new_per_day` minus those already started.
pub fn new_left(conn: &Connection, today: Date, new_per_day: u32) -> rusqlite::Result<usize> {
    let started: u32 = conn.query_row(
        "SELECT count(*) FROM cards WHERE introduced_day = ?1",
        [day::key(today)],
        |r| r.get(0),
    )?;
    Ok(new_per_day.saturating_sub(started) as usize)
}

/// Live cards that have been reviewed or put in the queue: everything but new words.
fn candidates(
    conn: &Connection,
    today: Date,
    pack: Option<&str>,
) -> rusqlite::Result<Vec<Candidate>> {
    let mut stmt = conn.prepare(
        "SELECT c.word_id, c.stability, c.last_review_day, c.due_day <= ?1,
                EXISTS (SELECT 1 FROM error_log e WHERE e.word_id = c.word_id AND NOT e.fixed)
         FROM cards c JOIN words w ON w.id = c.word_id
         WHERE w.deleted_at IS NULL AND c.suspended = 0
           AND (c.stability IS NOT NULL OR c.due_day IS NOT NULL)
           AND (?2 IS NULL OR EXISTS (SELECT 1 FROM json_each(w.tags) WHERE value = ?2))",
    )?;
    let rows = stmt.query_map(params![day::key(today), pack], |r| {
        let stability: Option<f64> = r.get(1)?;
        let last: Option<String> = r.get(2)?;
        let due: Option<bool> = r.get(3)?;
        Ok(Candidate {
            word_id: r.get(0)?,
            urgency: urgency(stability, last.and_then(|d| d.parse().ok()), today),
            unfixed: r.get(4)?,
            due: due.unwrap_or(false),
        })
    })?;
    rows.collect()
}

fn urgency(stability: Option<f64>, last_review: Option<Date>, today: Date) -> f64 {
    match (stability, last_review) {
        (Some(s), Some(last)) if s > 0.0 => {
            let days = today
                .since(last)
                .map(|span| span.get_days())
                .unwrap_or(0)
                .max(0);
            f64::from(days) / s
        }
        _ => f64::INFINITY,
    }
}

/// New words in the order they're introduced: captures (oldest first), then other
/// words I added, then the built-in packs in order.
fn new_words(
    conn: &Connection,
    pack: Option<&str>,
    plan_pack: Option<&str>,
) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT w.id, w.headword, w.origin, w.captured_at, w.created_at,
                EXISTS (SELECT 1 FROM json_each(w.tags) WHERE value = ?2)
         FROM cards c JOIN words w ON w.id = c.word_id
         WHERE w.deleted_at IS NULL AND c.suspended = 0
           AND c.stability IS NULL AND c.due_day IS NULL
           AND (?1 IS NULL OR EXISTS (SELECT 1 FROM json_each(w.tags) WHERE value = ?1))",
    )?;
    let library = packs::library();
    let position: HashMap<&str, usize> = library
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.headword.as_str(), i))
        .collect();
    let mut words: Vec<(u8, i64, i64)> = stmt
        .query_map(params![pack, plan_pack], |r| {
            let id: i64 = r.get(0)?;
            let headword: String = r.get(1)?;
            let origin: String = r.get(2)?;
            let captured_at: Option<i64> = r.get(3)?;
            let at: i64 = r.get(4)?;
            let in_plan: bool = r.get(5)?;
            // Anything I captured comes first, even a built-in word I met while reading;
            // then the plan's pack for today.
            if let Some(captured_at) = captured_at {
                return Ok((0, captured_at, id));
            }
            let place = position.get(headword.as_str()).map(|&i| i as i64);
            Ok(match origin.as_str() {
                _ if in_plan => (1, place.unwrap_or(at), id),
                o if o.starts_with("builtin") => match place {
                    Some(i) => (3, i, id),
                    None => (4, at, id),
                },
                _ => (2, at, id),
            })
        })?
        .collect::<Result<_, _>>()?;
    words.sort();
    Ok(words.into_iter().map(|(_, _, id)| id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::civil::date;

    const TODAY: Date = date(2026, 10, 13);

    fn limits(session_size: u32, new_per_day: u32) -> Limits<'static> {
        Limits {
            session_size,
            new_per_day,
            plan_pack: None,
        }
    }

    struct Fixture {
        ledger: Ledger,
    }

    impl Fixture {
        fn new() -> Fixture {
            Fixture {
                ledger: Ledger::open_in_memory().unwrap(),
            }
        }

        fn word(&self, headword: &str, origin: &str, tags: &str) -> i64 {
            let conn = self.ledger.conn();
            conn.execute(
                "INSERT INTO words (headword, origin, tags, created_at) VALUES (?1, ?2, ?3, 0)",
                params![headword, origin, tags],
            )
            .unwrap();
            let id = conn.last_insert_rowid();
            conn.execute("INSERT INTO cards (word_id) VALUES (?1)", [id])
                .unwrap();
            id
        }

        fn reviewed(&self, id: i64, stability: f64, last: &str, due: &str) {
            self.ledger
                .conn()
                .execute(
                    "UPDATE cards SET stability = ?2, difficulty = 5, last_review_day = ?3,
                     due_day = ?4 WHERE word_id = ?1",
                    params![id, stability, last, due],
                )
                .unwrap();
        }

        fn miss(&self, id: i64) {
            self.ledger
                .conn()
                .execute(
                    "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                     VALUES (?1, 'x', 'y', 0, 1, 'practice', 0, '2026-10-01')",
                    [id],
                )
                .unwrap();
        }

        fn build(&self, limits: Limits, selection: &Selection, seen: &[i64]) -> Batch {
            let seen: HashSet<i64> = seen.iter().copied().collect();
            build(self.ledger.conn(), TODAY, limits, selection, &seen).unwrap()
        }
    }

    #[test]
    fn error_log_first_then_due_then_new() {
        let f = Fixture::new();
        let new = f.word("new", "builtin", "[]");
        let due = f.word("due", "builtin", "[]");
        f.reviewed(due, 10.0, "2026-10-01", "2026-10-11");
        let slip = f.word("slip", "builtin", "[]");
        f.reviewed(slip, 10.0, "2026-10-12", "2026-10-13");
        f.miss(slip);
        let batch = f.build(limits(20, 10), &Selection::Daily, &[]);
        assert_eq!(batch.words, vec![slip, due, new]);
        assert_eq!(batch.fill, Fill::Normal);
    }

    #[test]
    fn lowest_recall_first_within_a_tier() {
        let f = Fixture::new();
        // a: 12 days on a 10-day stability, t/S = 1.2. b: 2 days on 1 day, t/S = 2.0,
        // so b is weaker. A card never reviewed is weakest of all.
        let a = f.word("a", "builtin", "[]");
        f.reviewed(a, 10.0, "2026-10-01", "2026-10-11");
        let b = f.word("b", "builtin", "[]");
        f.reviewed(b, 1.0, "2026-10-11", "2026-10-12");
        let never = f.word("never", "log", "[]");
        f.ledger
            .conn()
            .execute(
                "UPDATE cards SET due_day = '2026-10-13' WHERE word_id = ?1",
                [never],
            )
            .unwrap();
        assert_eq!(
            f.build(limits(20, 0), &Selection::Daily, &[]).words,
            vec![never, b, a]
        );
    }

    #[test]
    fn a_batch_never_dumps_the_backlog() {
        let f = Fixture::new();
        for i in 0..30 {
            let id = f.word(&format!("w{i}"), "builtin", "[]");
            f.reviewed(id, 5.0, "2026-09-01", "2026-09-06");
        }
        assert_eq!(
            f.build(limits(20, 10), &Selection::Daily, &[]).words.len(),
            20
        );
    }

    #[test]
    fn new_words_respect_the_daily_limit() {
        let f = Fixture::new();
        for i in 0..5 {
            f.word(&format!("n{i}"), "builtin", "[]");
        }
        let started = f.word("started", "builtin", "[]");
        f.ledger
            .conn()
            .execute(
                "UPDATE cards SET introduced_day = '2026-10-13', due_day = '2026-10-14'
                 WHERE word_id = ?1",
                [started],
            )
            .unwrap();
        assert_eq!(
            f.build(limits(20, 3), &Selection::Daily, &[]).words.len(),
            2
        );
    }

    #[test]
    fn the_plans_pack_comes_after_captures_and_before_other_new_words() {
        let f = Fixture::new();
        let other = f.word("colour", "builtin", "[]");
        let planned = f.word("travelling", "builtin", "[\"double-l\"]");
        let captured = f.word("ephemeral", "capture", "[]");
        f.ledger
            .conn()
            .execute("UPDATE words SET captured_at = 1 WHERE id = ?1", [captured])
            .unwrap();
        let limits = Limits {
            plan_pack: Some("double-l"),
            ..limits(20, 10)
        };
        assert_eq!(
            f.build(limits, &Selection::Daily, &[]).words,
            vec![captured, planned, other]
        );
    }

    #[test]
    fn captures_come_before_built_in_words() {
        let f = Fixture::new();
        let builtin = f.word("colour", "builtin", "[]");
        let captured = f.word("ephemeral", "capture", "[]");
        assert_eq!(
            f.build(limits(20, 10), &Selection::Daily, &[]).words,
            vec![captured, builtin]
        );
    }

    #[test]
    fn practice_new_takes_todays_captures_oldest_first() {
        let f = Fixture::new();
        let builtin = f.word("separate", "builtin", "[]");
        let captured = f.word("ephemeral", "capture", "[]");
        let yesterday = f.word("lucid", "capture", "[]");
        let conn = f.ledger.conn();
        for (id, at) in [(builtin, 200), (captured, 100), (yesterday, 10)] {
            conn.execute(
                "UPDATE words SET captured_at = ?2 WHERE id = ?1",
                params![id, at],
            )
            .unwrap();
        }
        let today = Selection::Captured { from: 50, to: 300 };
        assert_eq!(
            f.build(limits(20, 0), &today, &[]).words,
            vec![captured, builtin]
        );
        assert!(
            f.build(
                limits(20, 0),
                &Selection::Captured { from: 300, to: 400 },
                &[]
            )
            .words
            .is_empty()
        );
        assert_eq!(
            f.build(limits(20, 0), &today, &[captured]).words,
            vec![builtin],
            "Enter after the summary moves on: it doesn't repeat"
        );
        assert!(
            f.build(limits(20, 0), &today, &[captured, builtin])
                .words
                .is_empty()
        );
    }

    /// Back later the same day: nothing due, today's new words done. More new words,
    /// not the ones just practised again.
    #[test]
    fn nothing_due_and_the_limit_used_gives_more_new_words() {
        let f = Fixture::new();
        let done = f.word("done", "builtin", "[]");
        f.reviewed(done, 2.0, "2026-10-13", "2026-10-15");
        let fresh: Vec<i64> = (0..3)
            .map(|i| f.word(&format!("fresh{i}"), "builtin", "[]"))
            .collect();
        let batch = f.build(limits(2, 0), &Selection::Daily, &[]);
        assert_eq!(batch.fill, Fill::MoreNew);
        assert_eq!(
            batch.words,
            fresh[..2],
            "a session's worth, beyond the limit"
        );
    }

    #[test]
    fn nothing_due_gives_the_weakest_words() {
        let f = Fixture::new();
        let strong = f.word("strong", "builtin", "[]");
        f.reviewed(strong, 50.0, "2026-10-12", "2026-12-01");
        let weak = f.word("weak", "builtin", "[]");
        f.reviewed(weak, 2.0, "2026-10-12", "2026-10-14");
        let batch = f.build(limits(20, 0), &Selection::Daily, &[]);
        assert_eq!(batch.words, vec![weak, strong]);
        assert_eq!(batch.fill, Fill::Weakest);
        let next = f.build(limits(20, 0), &Selection::Daily, &[weak]);
        assert_eq!(
            next.words,
            vec![strong],
            "seen words wait while others are left"
        );
        let again = f.build(limits(20, 0), &Selection::Daily, &[weak, strong]);
        assert_eq!(
            again.words,
            vec![weak, strong],
            "then they come round again"
        );
    }

    #[test]
    fn suspended_and_deleted_words_never_come() {
        let f = Fixture::new();
        let suspended = f.word("paused", "builtin", "[]");
        let deleted = f.word("gone", "builtin", "[]");
        let conn = f.ledger.conn();
        conn.execute(
            "UPDATE cards SET suspended = 1 WHERE word_id = ?1",
            [suspended],
        )
        .unwrap();
        conn.execute("UPDATE words SET deleted_at = 1 WHERE id = ?1", [deleted])
            .unwrap();
        assert!(
            f.build(limits(20, 10), &Selection::Daily, &[])
                .words
                .is_empty()
        );
    }

    #[test]
    fn a_pack_drill_takes_only_the_pack_past_the_new_limit() {
        let f = Fixture::new();
        let a = f.word("colour", "builtin", r#"["our-re"]"#);
        let b = f.word("centre", "builtin", r#"["our-re"]"#);
        f.word("separate", "builtin", r#"["unstressed"]"#);
        let reviewed = f.word("honour", "builtin", r#"["our-re"]"#);
        f.reviewed(reviewed, 30.0, "2026-10-12", "2026-11-11");
        let batch = f.build(limits(20, 0), &Selection::Pack("our-re".into()), &[]);
        let mut words = batch.words.clone();
        words.sort();
        assert_eq!(words, vec![a, b, reviewed]);
    }
    #[test]
    fn a_label_drills_my_slips_with_it_then_its_pack() {
        let f = Fixture::new();
        let missed_once = f.word("centre", "builtin", r#"["our-re"]"#);
        let missed_twice = f.word("colour", "builtin", r#"["our-re"]"#);
        let other_slip = f.word("separate", "builtin", "[]");
        let pack_only = f.word("favour", "builtin", r#"["our-re"]"#);
        let label = |id: i64, labels: &str| {
            f.ledger
                .conn()
                .execute(
                    "INSERT INTO attempts (word_id, target, typed, correct, graded, context,
                                           labels, at, day)
                     VALUES (?1, 'x', 'y', 0, 1, 'practice', ?2, 0, '2026-10-01')",
                    params![id, labels],
                )
                .unwrap();
        };
        label(missed_once, r#"["our_re"]"#);
        label(missed_twice, r#"["our_re"]"#);
        label(missed_twice, r#"["our_re"]"#);
        label(other_slip, r#"["unstressed_vowel"]"#);
        let batch = f.build(limits(20, 0), &Selection::Label("our_re".into()), &[]);
        assert_eq!(
            batch.words,
            vec![missed_twice, missed_once, pack_only],
            "my slips first, most missed first, then the pack (new_per_day aside)"
        );
        let next = f.build(
            limits(20, 0),
            &Selection::Label("our_re".into()),
            &batch.words,
        );
        assert!(next.words.is_empty() || !next.words.contains(&other_slip));
    }
}
