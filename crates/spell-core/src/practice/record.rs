//! Saving practice: every answer the moment I give it, so `:q` or Ctrl-c never loses
//! anything.
//!
//! An answer is always an attempt. It is also the card's FSRS review (and `graded`)
//! when all of these hold:
//! - it's a Recall answer (Study is never graded);
//! - the card has no review today yet (one graded review per card per day);
//! - the card is due, or the answer is wrong. Stability only grows when a due card is
//!   reviewed, but a miss anywhere is a miss (an Again review).

use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, Transaction, params};

use super::card::{self, Card, Mode};
use crate::align::{Op, align};
use crate::cloze;
use crate::day::{self, Calendar};
use crate::grade::{self, Rules, Verdict};
use crate::labels::{Label, WordFacts, classify};
use crate::lex::Lexicon;
use crate::options::Spelling;
use crate::scheduler::{Memory, Rating, Scheduler, gave_up, rating_for};

/// What the answer was given in.
#[derive(Clone, Copy, Debug)]
pub struct Answer<'a> {
    pub session_id: Option<i64>,
    pub word_id: i64,
    pub typed: &'a str,
    pub mode: Mode,
    /// How many letters hints revealed.
    pub hints: u32,
}

/// The clock, the calendar and the settings an answer is judged with.
#[derive(Clone, Copy)]
pub struct Judge<'a> {
    pub now: Timestamp,
    pub calendar: &'a Calendar,
    pub scheduler: &'a Scheduler,
    pub spelling: Spelling,
    /// The dictionary, when there is one: Oxford spelling's -ize forms come from it.
    pub lexicon: Option<&'a Lexicon>,
}

impl Judge<'_> {
    pub fn today(&self) -> Date {
        self.calendar.day_of(self.now)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub attempt_id: i64,
    /// What I typed, tidied (as saved).
    pub typed: String,
    /// Right, with a note (`capital W`), or wrong. A right answer after hints that
    /// gave half the word away still says `Correct` here, but `correct` is false.
    pub verdict: Verdict,
    /// Counts as right: in the error log, the fixed rule and the mode rule.
    pub correct: bool,
    /// Hints gave half the word or more away.
    pub gave_up: bool,
    pub ops: Vec<Op>,
    pub labels: Vec<Label>,
    /// The FSRS review, when the answer was graded.
    pub review: Option<Review>,
    /// Why it wasn't graded, when it wasn't.
    pub unrated: Option<Unrated>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unrated {
    /// Study is a copy of a word just shown.
    Study,
    /// The word already has today's review.
    AlreadyToday,
    /// A right answer on a card that isn't due doesn't change its schedule.
    NotDue,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Review {
    pub id: i64,
    pub rating: Rating,
    pub due_day: Date,
    pub interval_days: i64,
}

/// Saves an answer: the attempt, and the review if it's graded.
pub fn answer(conn: &mut Connection, answer: Answer, judge: Judge) -> rusqlite::Result<Outcome> {
    let tx = conn.transaction()?;
    let card = card::load(&tx, answer.word_id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    let today = judge.today();

    let oxford_forms = match (judge.spelling, judge.lexicon) {
        (Spelling::Oxford, Some(lex)) => lex.oxford_forms(&card.headword),
        _ => Vec::new(),
    };
    let rules = Rules {
        spelling: judge.spelling,
        us_form: card.us_form.as_deref(),
        oxford_forms: &oxford_forms,
    };
    let verdict = grade::grade(answer.typed, &card.headword, rules);
    let typed = grade::normalise(answer.typed);
    let gave_up = gave_up(answer.hints, cloze::letters(&card.headword));
    let correct = verdict.is_correct() && !gave_up;
    let ops = align(&typed, &card.headword);
    // A wrong spelling gets labels. Giving up with hints is a miss, but there's no
    // spelling mistake to label.
    let labels = if verdict.is_correct() {
        Vec::new()
    } else {
        let facts = WordFacts {
            tags: &card.tags,
            us_form: card.us_form.as_deref(),
        };
        classify(&typed, &card.headword, &ops, facts)
    };

    let unrated = if answer.mode == Mode::Study {
        Some(Unrated::Study)
    } else if card::reviewed_on(&tx, card.word_id, today)? {
        Some(Unrated::AlreadyToday)
    } else if correct && card.memory.is_some() && !card.is_due(today) {
        Some(Unrated::NotDue)
    } else {
        None
    };
    let graded = unrated.is_none();
    tx.execute(
        "INSERT INTO attempts (word_id, target, typed, correct, graded, context, ops, labels,
                               hints, session_id, at, day)
         VALUES (?1, ?2, ?3, ?4, ?5, 'practice', ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            card.word_id,
            card.headword,
            typed,
            correct,
            graded,
            serde_json::to_string(&ops).expect("ops serialise"),
            serde_json::to_string(&labels).expect("labels serialise"),
            answer.hints,
            answer.session_id,
            judge.now.as_second(),
            day::key(today),
        ],
    )?;
    let attempt_id = tx.last_insert_rowid();

    // A new word counts against new_per_day from the day it's first answered.
    let was_new = card.memory.is_none() && card.due_day.is_none();
    if was_new {
        tx.execute(
            "UPDATE cards SET introduced_day = ?2 WHERE word_id = ?1",
            params![card.word_id, day::key(today)],
        )?;
    }

    let review = if graded {
        let rating = rating_for(correct, answer.hints, cloze::letters(&card.headword));
        Some(review(&tx, &card, attempt_id, rating, judge)?)
    } else {
        // A word just studied stays in the queue (due today) until its Recall.
        if was_new {
            tx.execute(
                "UPDATE cards SET due_day = ?2 WHERE word_id = ?1",
                params![card.word_id, day::key(today)],
            )?;
        }
        None
    };
    tx.commit()?;
    Ok(Outcome {
        attempt_id,
        typed,
        verdict,
        correct,
        gave_up,
        ops,
        labels,
        review,
        unrated,
    })
}

/// Stores a review and moves the card on.
fn review(
    tx: &Transaction,
    card: &Card,
    attempt_id: i64,
    rating: Rating,
    judge: Judge,
) -> rusqlite::Result<Review> {
    let today = judge.today();
    let next = judge
        .scheduler
        .review(card.memory, card.last_review_day, today, rating);
    tx.execute(
        "INSERT INTO reviews (word_id, attempt_id, at, day, rating, mode, elapsed_days,
                              stability_before, difficulty_before, stability, difficulty, due_day)
         VALUES (?1, ?2, ?3, ?4, ?5, 'recall', ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            card.word_id,
            attempt_id,
            judge.now.as_second(),
            day::key(today),
            rating.number(),
            next.elapsed_days,
            card.memory.map(|m| m.stability),
            card.memory.map(|m| m.difficulty),
            next.memory.stability,
            next.memory.difficulty,
            day::key(next.due_day),
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "UPDATE cards SET stability = ?2, difficulty = ?3, due_day = ?4, last_review_day = ?5,
                          reps = reps + 1, lapses = lapses + ?6
         WHERE word_id = ?1",
        params![
            card.word_id,
            next.memory.stability,
            next.memory.difficulty,
            day::key(next.due_day),
            day::key(today),
            is_lapse(card.memory, rating),
        ],
    )?;
    Ok(Review {
        id,
        rating,
        due_day: next.due_day,
        interval_days: next.interval_days,
    })
}

/// A lapse is forgetting a card that had been learnt.
fn is_lapse(before: Option<Memory>, rating: Rating) -> i64 {
    i64::from(before.is_some() && rating == Rating::Again)
}

/// The 1–4 override on the result screen: recomputes the review from its stored
/// before-state with the new rating. The attempt and its labels stay as they were.
pub fn override_rating(
    conn: &mut Connection,
    review_id: i64,
    rating: Rating,
    scheduler: &Scheduler,
) -> rusqlite::Result<Review> {
    let tx = conn.transaction()?;
    let (word_id, day_key, old, elapsed, s, d): (i64, String, u8, i64, Option<f64>, Option<f64>) =
        tx.query_row(
            "SELECT word_id, day, rating, elapsed_days, stability_before, difficulty_before
             FROM reviews WHERE id = ?1",
            [review_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?;
    let before = s.zip(d).map(|(stability, difficulty)| Memory {
        stability,
        difficulty,
    });
    let today: Date = day_key.parse().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let next = scheduler.review_after(before, elapsed, today, rating);
    tx.execute(
        "UPDATE reviews SET rating = ?2, stability = ?3, difficulty = ?4, due_day = ?5
         WHERE id = ?1",
        params![
            review_id,
            rating.number(),
            next.memory.stability,
            next.memory.difficulty,
            day::key(next.due_day),
        ],
    )?;
    let old = Rating::from_number(old).unwrap_or(Rating::Good);
    tx.execute(
        "UPDATE cards SET stability = ?2, difficulty = ?3, due_day = ?4, lapses = lapses + ?5
         WHERE word_id = ?1",
        params![
            word_id,
            next.memory.stability,
            next.memory.difficulty,
            day::key(next.due_day),
            is_lapse(before, rating) - is_lapse(before, old),
        ],
    )?;
    tx.commit()?;
    Ok(Review {
        id: review_id,
        rating,
        due_day: next.due_day,
        interval_days: next.interval_days,
    })
}

/// `dd` on the result screen, and `u` to undo it. History is kept either way.
pub fn set_suspended(conn: &Connection, word_id: i64, suspended: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE cards SET suspended = ?2 WHERE word_id = ?1",
        params![word_id, suspended],
    )?;
    Ok(())
}

/// `gm`: my own mnemonic for a word. Empty text removes it.
pub fn set_mnemonic(conn: &Connection, word_id: i64, text: &str) -> rusqlite::Result<()> {
    let text = text.trim();
    conn.execute(
        "UPDATE words SET mnemonic = ?2 WHERE id = ?1",
        params![word_id, (!text.is_empty()).then_some(text)],
    )?;
    Ok(())
}

pub fn start_session(
    conn: &Connection,
    now: Timestamp,
    pack: Option<&str>,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO sessions (kind, started_at, pack) VALUES ('practice', ?1, ?2)",
        params![now.as_second(), pack],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn end_session(conn: &Connection, id: i64, now: Timestamp) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE sessions SET ended_at = ?2 WHERE id = ?1",
        params![id, now.as_second()],
    )?;
    Ok(())
}

/// How many cards will be due on `day`: the summary's "due tomorrow".
pub fn due_on(conn: &Connection, day: Date) -> rusqlite::Result<u32> {
    conn.query_row(
        "SELECT count(*) FROM cards c JOIN words w ON w.id = c.word_id
         WHERE w.deleted_at IS NULL AND c.suspended = 0 AND c.due_day <= ?1",
        [day::key(day)],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::tz::TimeZone;

    struct Fixture {
        ledger: Ledger,
        calendar: Calendar,
        scheduler: Scheduler,
        word: i64,
    }

    impl Fixture {
        /// A new word, "separate", tagged unstressed.
        fn new() -> Fixture {
            let ledger = Ledger::open_in_memory().unwrap();
            ledger
                .conn()
                .execute(
                    "INSERT INTO words (headword, syllables, tags, origin, created_at)
                     VALUES ('separate', 'sep·a·rate', '[\"unstressed\"]', 'builtin', 0)",
                    [],
                )
                .unwrap();
            let word = ledger.conn().last_insert_rowid();
            ledger
                .conn()
                .execute("INSERT INTO cards (word_id) VALUES (?1)", [word])
                .unwrap();
            Fixture {
                ledger,
                calendar: Calendar::new(TimeZone::UTC, day::DEFAULT_DAY_STARTS),
                scheduler: Scheduler::new(0.9),
                word,
            }
        }

        fn answer(&mut self, at: &str, typed: &str, mode: Mode, hints: u32) -> Outcome {
            let judge = Judge {
                now: at.parse().unwrap(),
                calendar: &self.calendar,
                scheduler: &self.scheduler,
                spelling: Spelling::Ise,
                lexicon: None,
            };
            let a = Answer {
                session_id: None,
                word_id: self.word,
                typed,
                mode,
                hints,
            };
            answer(self.ledger.conn_mut(), a, judge).unwrap()
        }

        fn card(&self) -> Card {
            card::load(self.ledger.conn(), self.word).unwrap().unwrap()
        }

        fn count(&self, sql: &str) -> i64 {
            self.ledger.conn().query_row(sql, [], |r| r.get(0)).unwrap()
        }
    }

    const DAY1: &str = "2026-10-13T10:00:00Z";
    const DAY1_LATER: &str = "2026-10-13T10:05:00Z";
    const DAY3: &str = "2026-10-15T10:00:00Z";

    #[test]
    fn study_is_never_graded_and_keeps_the_word_queued() {
        let mut f = Fixture::new();
        let out = f.answer(DAY1, "separate", Mode::Study, 0);
        assert!(out.review.is_none());
        assert_eq!(f.count("SELECT graded FROM attempts"), 0);
        let card = f.card();
        assert!(card.memory.is_none());
        assert_eq!(
            card.due_day,
            Some(jiff::civil::date(2026, 10, 13)),
            "due for its Recall"
        );
        assert_eq!(
            f.count("SELECT count(*) FROM cards WHERE introduced_day = '2026-10-13'"),
            1
        );
    }

    #[test]
    fn the_recall_after_study_is_the_days_review() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        let out = f.answer(DAY1_LATER, "separate", Mode::Recall, 0);
        let review = out.review.unwrap();
        assert_eq!(review.rating, Rating::Good);
        assert_eq!(review.due_day, jiff::civil::date(2026, 10, 15));
        assert_eq!(f.card().due_day, Some(review.due_day));
    }

    #[test]
    fn one_graded_review_per_card_per_day() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        assert!(f.answer(DAY1, "seperate", Mode::Recall, 0).review.is_some());
        let again = f.answer(DAY1_LATER, "separate", Mode::Recall, 0);
        assert!(again.review.is_none(), "the re-show isn't graded");
        assert_eq!(f.count("SELECT count(*) FROM reviews"), 1);
        assert_eq!(
            f.count("SELECT count(*) FROM attempts"),
            3,
            "every attempt is kept"
        );
    }

    #[test]
    fn a_miss_is_labelled_and_rated_again() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        let out = f.answer(DAY1_LATER, "seperate", Mode::Recall, 0);
        assert!(!out.correct);
        assert_eq!(out.labels, vec![Label::UnstressedVowel, Label::WrongVowel]);
        assert_eq!(out.review.unwrap().rating, Rating::Again);
        assert_eq!(out.review.unwrap().interval_days, 1);
    }

    #[test]
    fn hints_make_it_hard_and_half_the_word_is_giving_up() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        assert_eq!(
            f.answer(DAY1, "separate", Mode::Recall, 2)
                .review
                .unwrap()
                .rating,
            Rating::Hard
        );

        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        let out = f.answer(DAY1, "separate", Mode::Recall, 4);
        assert!(out.gave_up && !out.correct && out.labels.is_empty());
        assert_eq!(out.review.unwrap().rating, Rating::Again);
        assert_eq!(f.count("SELECT correct FROM attempts WHERE graded = 1"), 0);
    }

    #[test]
    fn giving_up_keeps_my_last_real_misspelling_in_the_error_log() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        f.answer(DAY1, "seperate", Mode::Recall, 0);
        let gave_up = f.answer(DAY3, "separate", Mode::Recall, 4);
        assert!(gave_up.gave_up);
        let last_wrong: String = f
            .ledger
            .conn()
            .query_row("SELECT last_wrong FROM error_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(last_wrong, "seperate");
        assert_eq!(
            f.count("SELECT misses FROM error_log"),
            2,
            "it still counts as a miss"
        );
    }

    #[test]
    fn a_right_answer_on_a_card_not_due_is_not_a_review() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        f.answer(DAY1, "separate", Mode::Recall, 0); // due on DAY3
        let early = f.answer("2026-10-14T10:00:00Z", "separate", Mode::Recall, 0);
        assert!(
            early.review.is_none(),
            "stability only grows when a card is due"
        );
        let miss = f.answer("2026-10-14T10:01:00Z", "seperate", Mode::Recall, 0);
        assert_eq!(
            miss.review.unwrap().rating,
            Rating::Again,
            "a miss anywhere counts"
        );
    }

    #[test]
    fn a_second_review_on_a_later_day() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        let first = f.answer(DAY1, "separate", Mode::Recall, 0).review.unwrap();
        let second = f.answer(DAY3, "separate", Mode::Recall, 0).review.unwrap();
        assert!(second.interval_days > first.interval_days);
        assert_eq!(
            f.count("SELECT elapsed_days FROM reviews ORDER BY id DESC LIMIT 1"),
            2
        );
        assert_eq!(f.count("SELECT reps FROM cards"), 2);
    }

    #[test]
    fn override_recomputes_from_the_before_state() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        f.answer(DAY1, "separate", Mode::Recall, 0);
        let miss = f.answer(DAY3, "seperate", Mode::Recall, 0).review.unwrap();
        assert_eq!(f.count("SELECT lapses FROM cards"), 1);
        let good =
            override_rating(f.ledger.conn_mut(), miss.id, Rating::Good, &f.scheduler).unwrap();
        assert!(good.interval_days > miss.interval_days);
        assert_eq!(f.count("SELECT lapses FROM cards"), 0, "no longer a lapse");
        assert_eq!(
            f.count("SELECT rating FROM reviews WHERE id = (SELECT max(id) FROM reviews)"),
            3
        );
        assert_eq!(f.card().due_day, Some(good.due_day));
        // Overriding back gives exactly the first result.
        let back =
            override_rating(f.ledger.conn_mut(), miss.id, Rating::Again, &f.scheduler).unwrap();
        assert_eq!(back, miss);
        assert_eq!(
            f.count("SELECT correct FROM attempts ORDER BY id DESC LIMIT 1"),
            0,
            "attempt unchanged"
        );
    }

    #[test]
    fn suspend_and_mnemonic() {
        let f = Fixture::new();
        set_suspended(f.ledger.conn(), f.word, true).unwrap();
        assert!(f.card().suspended);
        set_suspended(f.ledger.conn(), f.word, false).unwrap();
        assert!(!f.card().suspended);
        set_mnemonic(f.ledger.conn(), f.word, "  there's a rat in sep-a-rat-e ").unwrap();
        assert_eq!(
            f.card().mnemonic.as_deref(),
            Some("there's a rat in sep-a-rat-e")
        );
        set_mnemonic(f.ledger.conn(), f.word, " ").unwrap();
        assert_eq!(f.card().mnemonic, None);
    }

    #[test]
    fn capitals_are_right_and_the_attempt_keeps_what_i_typed() {
        let mut f = Fixture::new();
        f.answer(DAY1, "separate", Mode::Study, 0);
        let out = f.answer(DAY1, "  Separate ", Mode::Recall, 0);
        assert!(out.correct);
        assert_eq!(
            out.verdict,
            Verdict::Correct {
                note: Some("lower-case s".into())
            }
        );
        let typed: String = f
            .ledger
            .conn()
            .query_row(
                "SELECT typed FROM attempts ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(typed, "Separate");
    }
}
