//! `:test`: the same 100 words every time, as Recall cards that only measure, then a
//! 300-word writing task. The plan runs it on days 1, 7 and 14; afterwards I can take
//! it any time.
//!
//! - **The list** is picked once and stored (`test_words`): the packs in order, each
//!   pack's words sorted by a fixed hash of the headword, taken in turn from every pack
//!   until there are 100. Later changes to the packs can't change it.
//! - **A run** is a `sessions` row of kind `test`. It ends (`ended_at`) only when its
//!   writing task is done, so `:test` picks up an unfinished run where it stopped.
//! - **Answers** are graded `test` attempts ([`record::measure`]): no review, no hints,
//!   no proof marks until the end. A miss joins my error log.
//! - **The report** compares every finished run: score per category, words fixed or
//!   regressed since the run before, errors per 100 words in the writing task, and
//!   repeat errors (words already in my error log before that day that I misspelt
//!   again that day).

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::align::Op;
use crate::day;
use crate::labels::Label;
use crate::packs;
use crate::writing::hash;

/// Words in the test.
pub const SIZE: usize = 100;
/// The writing task's length.
pub const WRITING_WORDS: u32 = 300;
/// The writing task: the same every run, so runs compare.
pub const PROMPT: &str =
    "Write 300 words to a colleague: your week, what went well, what comes next.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestWord {
    /// 1 to 100.
    pub position: u32,
    pub word_id: i64,
    pub headword: String,
    /// The pack it was picked from, for scores per category.
    pub category: String,
}

/// The test's words, in order. Picked and stored the first time.
pub fn words(conn: &mut Connection) -> rusqlite::Result<Vec<TestWord>> {
    let kept = stored(conn)?;
    if !kept.is_empty() {
        return Ok(kept);
    }
    let tx = conn.transaction()?;
    for (i, (word_id, category)) in pick(&tx)?.into_iter().enumerate() {
        tx.execute(
            "INSERT INTO test_words (position, word_id, category) VALUES (?1, ?2, ?3)",
            params![i as i64 + 1, word_id, category],
        )?;
    }
    tx.commit()?;
    stored(conn)
}

fn stored(conn: &Connection) -> rusqlite::Result<Vec<TestWord>> {
    conn.prepare(
        "SELECT t.position, t.word_id, w.headword, t.category
         FROM test_words t JOIN words w ON w.id = t.word_id ORDER BY t.position",
    )?
    .query_map([], |r| {
        Ok(TestWord {
            position: r.get(0)?,
            word_id: r.get(1)?,
            headword: r.get(2)?,
            category: r.get(3)?,
        })
    })?
    .collect()
}

/// (word id, pack) for up to [`SIZE`] built-in words, spread across the packs.
fn pick(conn: &Connection) -> rusqlite::Result<Vec<(i64, String)>> {
    let library = packs::library();
    let mut columns: Vec<(String, Vec<&str>)> = library
        .packs
        .iter()
        .map(|pack| {
            let mut words: Vec<&str> = pack.words.iter().map(String::as_str).collect();
            words.sort_by_key(|w| (hash(w), *w));
            (pack.slug.clone(), words)
        })
        .collect();
    let mut id_of =
        conn.prepare("SELECT id FROM words WHERE headword = ?1 AND deleted_at IS NULL")?;
    let mut picked: Vec<(i64, String)> = Vec::new();
    let mut taken = HashSet::new();
    let longest = columns.iter().map(|(_, w)| w.len()).max().unwrap_or(0);
    'rounds: for round in 0..longest {
        for (slug, words) in &mut columns {
            let Some(headword) = words.get(round) else {
                continue;
            };
            if !taken.insert(*headword) {
                continue;
            }
            if let Some(id) = id_of
                .query_row([headword], |r| r.get::<_, i64>(0))
                .optional()?
            {
                picked.push((id, slug.clone()));
                if picked.len() == SIZE {
                    break 'rounds;
                }
            }
        }
    }
    Ok(picked)
}

/// The run still going, if one is.
pub fn unfinished(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT id FROM sessions WHERE kind = 'test' AND ended_at IS NULL
         ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get(0),
    )
    .optional()
}

/// A new run. `plan_day` when the plan runs it.
pub fn start(conn: &Connection, now: Timestamp, plan_day: Option<u32>) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO sessions (kind, started_at, plan_day) VALUES ('test', ?1, ?2)",
        params![now.as_second(), plan_day],
    )?;
    Ok(conn.last_insert_rowid())
}

/// An unfinished run picked up on a plan test day counts for that day, unless it's
/// already some day's.
pub fn claim_for_plan(conn: &Connection, run: i64, n: u32) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE sessions SET plan_day = ?2 WHERE id = ?1 AND plan_day IS NULL",
        params![run, n],
    )?;
    Ok(())
}

/// The words this run has answered.
pub fn answered(conn: &Connection, run: i64) -> rusqlite::Result<HashSet<i64>> {
    conn.prepare("SELECT word_id FROM attempts WHERE session_id = ?1 AND context = 'test'")?
        .query_map([run], |r| r.get(0))?
        .collect()
}

/// The run's writing task: its `writings` row, and whether it's done.
pub fn writing(conn: &Connection, run: i64) -> rusqlite::Result<Option<(i64, bool)>> {
    conn.query_row(
        "SELECT id, ended_at IS NOT NULL FROM writings WHERE session_id = ?1 AND kind = 'test'
         ORDER BY id DESC LIMIT 1",
        [run],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Starts the writing task's `writings` row (its text is kept, as a draft's is).
pub fn start_writing(
    conn: &Connection,
    run: i64,
    now: Timestamp,
    today: Date,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO writings (kind, target_words, session_id, started_at, day)
         VALUES ('test', ?1, ?2, ?3, ?4)",
        params![WRITING_WORDS, run, now.as_second(), day::key(today)],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The run is done: its writing task is measured.
pub fn finish(conn: &Connection, run: i64, now: Timestamp) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE sessions SET ended_at = ?2 WHERE id = ?1 AND kind = 'test'",
        params![run, now.as_second()],
    )?;
    Ok(())
}

/// A word I got wrong in a run, for the proof marks at the end.
#[derive(Clone, Debug, PartialEq)]
pub struct Miss {
    pub headword: String,
    pub typed: String,
    pub ops: Vec<Op>,
    pub labels: Vec<Label>,
}

/// A run's misses, in the test's order.
pub fn misses(conn: &Connection, run: i64) -> rusqlite::Result<Vec<Miss>> {
    conn.prepare(
        "SELECT a.target, a.typed, a.ops, a.labels
         FROM attempts a LEFT JOIN test_words t ON t.word_id = a.word_id
         WHERE a.session_id = ?1 AND a.context = 'test' AND a.correct = 0
         ORDER BY t.position, a.id",
    )?
    .query_map([run], |r| {
        let ops: String = r.get(2)?;
        let labels: String = r.get(3)?;
        Ok(Miss {
            headword: r.get(0)?,
            typed: r.get(1)?,
            ops: serde_json::from_str(&ops).unwrap_or_default(),
            labels: serde_json::from_str(&labels).unwrap_or_default(),
        })
    })?
    .collect()
}

/// One finished run, as the report shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: i64,
    /// The local day it was taken on.
    pub day: String,
    pub plan_day: Option<u32>,
    pub right: u32,
    pub answered: u32,
    /// (category, right, answered), in the packs' order.
    pub categories: Vec<(String, u32, u32)>,
    /// The writing task's prose words and errors.
    pub words: u32,
    pub errors: u32,
    pub repeat_errors: u32,
    /// Words wrong in the run before and right in this one, and the other way round.
    pub fixed: Vec<String>,
    pub regressed: Vec<String>,
}

impl Run {
    /// Errors per 100 words in the writing task, when it has words.
    pub fn per_100(&self) -> Option<f64> {
        (self.words > 0).then(|| f64::from(self.errors) * 100.0 / f64::from(self.words))
    }
}

/// Every finished run, oldest first.
pub fn report(conn: &Connection) -> rusqlite::Result<Vec<Run>> {
    let runs: Vec<(i64, Option<u32>)> = conn
        .prepare(
            "SELECT id, plan_day FROM sessions WHERE kind = 'test' AND ended_at IS NOT NULL
             ORDER BY started_at, id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let order: HashMap<String, usize> = packs::library()
        .packs
        .iter()
        .enumerate()
        .map(|(i, p)| (p.slug.clone(), i))
        .collect();
    let mut report: Vec<Run> = Vec::new();
    let mut before: Option<HashMap<String, bool>> = None;
    for (id, plan_day) in runs {
        // Each word's answer in this run (its first, should there be two).
        let results: Vec<(String, String, bool, String)> = conn
            .prepare(
                "SELECT a.target, COALESCE(t.category, 'other'), a.correct, a.day
                 FROM attempts a LEFT JOIN test_words t ON t.word_id = a.word_id
                 WHERE a.session_id = ?1 AND a.context = 'test'
                 ORDER BY a.id",
            )?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut seen = HashSet::new();
        let mut now: HashMap<String, bool> = HashMap::new();
        let mut categories: HashMap<String, (u32, u32)> = HashMap::new();
        for (word, category, correct, _) in &results {
            if !seen.insert(word.clone()) {
                continue;
            }
            now.insert(word.clone(), *correct);
            let entry = categories.entry(category.clone()).or_default();
            entry.0 += u32::from(*correct);
            entry.1 += 1;
        }
        let mut categories: Vec<(String, u32, u32)> = categories
            .into_iter()
            .map(|(c, (right, of))| (c, right, of))
            .collect();
        categories
            .sort_by_key(|(c, _, _)| (order.get(c).copied().unwrap_or(usize::MAX), c.clone()));
        let day = results
            .first()
            .map(|(_, _, _, d)| d.clone())
            .unwrap_or_default();
        let (words, errors): (u32, u32) = conn
            .query_row(
                "SELECT words, errors FROM writings WHERE session_id = ?1 AND kind = 'test'
                 ORDER BY id DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        let (mut fixed, mut regressed) = (Vec::new(), Vec::new());
        if let Some(before) = &before {
            for (word, &right) in &now {
                match before.get(word) {
                    Some(false) if right => fixed.push(word.clone()),
                    Some(true) if !right => regressed.push(word.clone()),
                    _ => {}
                }
            }
        }
        fixed.sort();
        regressed.sort();
        report.push(Run {
            id,
            repeat_errors: repeat_errors(conn, &day)?,
            day,
            plan_day,
            right: now.values().filter(|&&r| r).count() as u32,
            answered: now.len() as u32,
            categories,
            words,
            errors,
            fixed,
            regressed,
        });
        before = Some(now);
    }
    Ok(report)
}

/// Distinct words already in my error log before `day` (a graded miss on an earlier
/// day) that I misspelt again on `day`.
pub fn repeat_errors(conn: &Connection, day: &str) -> rusqlite::Result<u32> {
    conn.query_row(
        "SELECT COUNT(DISTINCT a.word_id) FROM attempts a
         WHERE a.day = ?1 AND a.graded = 1 AND a.correct = 0 AND a.word_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM attempts b
                       WHERE b.word_id = a.word_id AND b.graded = 1 AND b.correct = 0
                         AND b.day < ?1)",
        [day],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::Calendar;
    use crate::db::Ledger;
    use crate::options::Spelling;
    use crate::practice::record::{self, Judge};
    use crate::scheduler::Scheduler;
    use jiff::tz::TimeZone;

    fn ledger() -> Ledger {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let calendar = Calendar::new(TimeZone::UTC, 4);
        crate::seed::seed(ledger.conn_mut(), Timestamp::UNIX_EPOCH, &calendar).unwrap();
        ledger
    }

    /// Answers a word in a run at `now`.
    fn answer(ledger: &mut Ledger, run: i64, word: &TestWord, typed: &str, now: Timestamp) {
        let calendar = Calendar::new(TimeZone::UTC, 4);
        let scheduler = Scheduler::new(0.9);
        let judge = Judge {
            now,
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: Spelling::Ise,
            lexicon: None,
        };
        record::measure(ledger.conn_mut(), run, word.word_id, typed, judge).unwrap();
    }

    #[test]
    fn the_list_is_picked_once_across_every_pack() {
        let mut ledger = ledger();
        let list = words(ledger.conn_mut()).unwrap();
        assert_eq!(list.len(), SIZE);
        let categories: HashSet<&str> = list.iter().map(|w| w.category.as_str()).collect();
        assert_eq!(categories.len(), packs::library().packs.len(), "every pack");
        let distinct: HashSet<i64> = list.iter().map(|w| w.word_id).collect();
        assert_eq!(distinct.len(), SIZE);
        // Stored: the same list again, even once a word in it is deleted.
        ledger
            .conn()
            .execute(
                "UPDATE words SET deleted_at = 1 WHERE id = ?1",
                [list[0].word_id],
            )
            .unwrap();
        assert_eq!(words(ledger.conn_mut()).unwrap(), list);
    }

    #[test]
    fn an_answer_measures_without_touching_the_schedule() {
        let mut ledger = ledger();
        let list = words(ledger.conn_mut()).unwrap();
        let run = start(ledger.conn(), Timestamp::UNIX_EPOCH, None).unwrap();
        let word = &list[0];
        let card_before: (Option<f64>, Option<String>) = ledger
            .conn()
            .query_row(
                "SELECT stability, due_day FROM cards WHERE word_id = ?1",
                [word.word_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        answer(&mut ledger, run, word, "zzz", Timestamp::UNIX_EPOCH);
        let conn = ledger.conn();
        let reviews: i64 = conn
            .query_row("SELECT COUNT(*) FROM reviews", [], |r| r.get(0))
            .unwrap();
        assert_eq!(reviews, 0);
        let card_after: (Option<f64>, Option<String>) = conn
            .query_row(
                "SELECT stability, due_day FROM cards WHERE word_id = ?1",
                [word.word_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(card_after, card_before);
        let in_log: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM error_log WHERE word_id = ?1)",
                [word.word_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(in_log, "a test miss joins my error log");
        assert_eq!(
            crate::practice::card::mode_of(conn, word.word_id, Some(21)).unwrap(),
            crate::practice::Mode::Study,
            "and doesn't change how its card is shown"
        );
        assert_eq!(answered(conn, run).unwrap(), HashSet::from([word.word_id]));
        assert_eq!(misses(conn, run).unwrap()[0].typed, "zzz");
    }

    #[test]
    fn the_report_compares_finished_runs() {
        let mut ledger = ledger();
        let list = words(ledger.conn_mut()).unwrap();
        let day1 = Timestamp::from_second(86_400 * 10 + 43_200).unwrap();
        let day8 = Timestamp::from_second(86_400 * 17 + 43_200).unwrap();
        let first = start(ledger.conn(), day1, Some(1)).unwrap();
        answer(&mut ledger, first, &list[0], "wrong", day1);
        answer(
            &mut ledger,
            first,
            &list[1],
            &list[1].headword.clone(),
            day1,
        );
        finish(ledger.conn(), first, day1).unwrap();
        let unfinished_run = start(ledger.conn(), day1, None).unwrap();
        answer(&mut ledger, unfinished_run, &list[2], "wrong", day1);
        assert_eq!(unfinished(ledger.conn()).unwrap(), Some(unfinished_run));
        finish(ledger.conn(), unfinished_run, day1).unwrap();
        ledger
            .conn()
            .execute(
                "UPDATE sessions SET ended_at = NULL WHERE id = ?1",
                [unfinished_run],
            )
            .unwrap();

        let second = start(ledger.conn(), day8, Some(7)).unwrap();
        answer(
            &mut ledger,
            second,
            &list[0],
            &list[0].headword.clone(),
            day8,
        );
        answer(&mut ledger, second, &list[1], "wrong", day8);
        let writing =
            start_writing(ledger.conn(), second, day8, jiff::civil::date(1970, 1, 18)).unwrap();
        ledger
            .conn()
            .execute(
                "UPDATE writings SET words = 200, errors = 3, ended_at = 1 WHERE id = ?1",
                [writing],
            )
            .unwrap();
        finish(ledger.conn(), second, day8).unwrap();

        let report = report(ledger.conn()).unwrap();
        assert_eq!(report.len(), 2, "the unfinished run isn't in it");
        assert_eq!((report[0].right, report[0].answered), (1, 2));
        assert_eq!(report[0].plan_day, Some(1));
        assert_eq!(report[1].fixed, [list[0].headword.clone()]);
        assert_eq!(report[1].regressed, [list[1].headword.clone()]);
        assert_eq!(report[1].per_100(), Some(1.5));
        assert_eq!(report[1].day, "1970-01-18");
        // list[1] was right on day 1, so its miss on day 8 isn't a repeat; list[0] was
        // missed on day 1 but right on day 8.
        assert_eq!(report[1].repeat_errors, 0);
        assert_eq!(report[0].repeat_errors, 0);
    }

    #[test]
    fn a_run_is_claimed_for_a_plan_day_only_once() {
        let ledger = ledger();
        let conn = ledger.conn();
        let run = start(conn, Timestamp::UNIX_EPOCH, None).unwrap();
        claim_for_plan(conn, run, 7).unwrap();
        claim_for_plan(conn, run, 14).unwrap();
        let day: u32 = conn
            .query_row("SELECT plan_day FROM sessions WHERE id = ?1", [run], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(day, 7);
    }

    #[test]
    fn a_repeat_error_was_in_the_log_before_that_day() {
        let mut ledger = ledger();
        let list = words(ledger.conn_mut()).unwrap();
        let day1 = Timestamp::from_second(86_400 * 10 + 43_200).unwrap();
        let day2 = Timestamp::from_second(86_400 * 11 + 43_200).unwrap();
        let run = start(ledger.conn(), day1, None).unwrap();
        answer(&mut ledger, run, &list[0], "wrong", day1);
        answer(&mut ledger, run, &list[0], "again", day2);
        answer(&mut ledger, run, &list[1], "wrong", day2);
        assert_eq!(repeat_errors(ledger.conn(), "1970-01-12").unwrap(), 1);
        assert_eq!(repeat_errors(ledger.conn(), "1970-01-11").unwrap(), 0);
    }
}
