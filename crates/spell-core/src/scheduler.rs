//! Scheduling: FSRS-6 (the `fsrs` crate's next-state calculation), with the app's
//! rules around it.
//!
//! - A card gets at most one graded review per day: its first Recall or Listen answer
//!   that day. Study, and re-shows after a miss, are never reviews. (The caller decides
//!   whether an answer is graded; this module only schedules.)
//! - No minute-long learning steps: the re-show later in the session does that job.
//!   Every interval is at least one day, a miss is due again the next day, and a card
//!   is due on a day.
//! - Ratings: wrong is Again; right with a hint is Hard; hints covering half the word
//!   or more are Again (that's giving up); right is Good. Easy only comes from the 1-4
//!   override on the result screen.

use fsrs::{FSRS, MemoryState};
use jiff::Span;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl Rating {
    pub fn from_number(n: u8) -> Option<Rating> {
        match n {
            1 => Some(Rating::Again),
            2 => Some(Rating::Hard),
            3 => Some(Rating::Good),
            4 => Some(Rating::Easy),
            _ => None,
        }
    }

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Rating::Again => "Again",
            Rating::Hard => "Hard",
            Rating::Good => "Good",
            Rating::Easy => "Easy",
        }
    }
}

/// Whether hints gave too much away: half the letters or more is giving up.
pub fn gave_up(hints: u32, letters: usize) -> bool {
    hints > 0 && (hints as usize) * 2 >= letters
}

/// The rating an answer earns. `letters` is how many letters the word has.
pub fn rating_for(correct: bool, hints: u32, letters: usize) -> Rating {
    if !correct || gave_up(hints, letters) {
        Rating::Again
    } else if hints > 0 {
        Rating::Hard
    } else {
        Rating::Good
    }
}

/// A card's FSRS memory: stability in days, difficulty from 1 to 10.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub stability: f64,
    pub difficulty: f64,
}

/// What a review does to a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scheduled {
    pub memory: Memory,
    /// Whole days since the previous review (0 for the first).
    pub elapsed_days: i64,
    pub interval_days: i64,
    pub due_day: Date,
}

pub struct Scheduler {
    fsrs: FSRS,
    retention: f32,
}

impl Scheduler {
    /// With FSRS-6's default parameters (there's no optimiser yet).
    pub fn new(retention: f64) -> Scheduler {
        Scheduler {
            fsrs: FSRS::new(&[]).expect("the default parameters are valid"),
            retention: retention as f32,
        }
    }

    /// The card's next state after a review today. `before` is `None` for a new card.
    pub fn review(
        &self,
        before: Option<Memory>,
        last_review: Option<Date>,
        today: Date,
        rating: Rating,
    ) -> Scheduled {
        let elapsed_days = last_review
            .and_then(|last| today.since(last).ok())
            .map(|span| i64::from(span.get_days()).max(0))
            .unwrap_or(0);
        self.review_after(before, elapsed_days, today, rating)
    }

    /// The same, from the days since the previous review: an override on the result
    /// screen recomputes a stored review from its before-state this way.
    pub fn review_after(
        &self,
        before: Option<Memory>,
        elapsed_days: i64,
        today: Date,
        rating: Rating,
    ) -> Scheduled {
        let state = before.map(|m| MemoryState {
            stability: m.stability as f32,
            difficulty: m.difficulty as f32,
        });
        let next = self
            .fsrs
            .next_states(state, self.retention, elapsed_days as u32)
            .expect("FSRS accepts any valid state");
        let item = match rating {
            Rating::Again => next.again,
            Rating::Hard => next.hard,
            Rating::Good => next.good,
            Rating::Easy => next.easy,
        };
        // At least a day: anything shorter is the in-session re-show's job. A miss
        // comes back the next day, whatever FSRS would allow a well-known word: that
        // day is the relearning step. Its memory state is still FSRS's.
        let interval_days = match rating {
            Rating::Again => 1,
            _ => (item.interval.round() as i64).max(1),
        };
        Scheduled {
            memory: Memory {
                stability: f64::from(item.memory.stability),
                difficulty: f64::from(item.memory.difficulty),
            },
            elapsed_days,
            interval_days,
            due_day: today
                .checked_add(Span::new().days(interval_days))
                .expect("a due day within jiff's range"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn scheduler() -> Scheduler {
        Scheduler::new(0.90)
    }

    #[test]
    fn ratings_follow_the_rules() {
        assert_eq!(rating_for(false, 0, 8), Rating::Again);
        assert_eq!(rating_for(true, 0, 8), Rating::Good);
        assert_eq!(rating_for(true, 1, 8), Rating::Hard);
        assert_eq!(rating_for(true, 3, 8), Rating::Hard);
        assert_eq!(
            rating_for(true, 4, 8),
            Rating::Again,
            "half the word is giving up"
        );
        assert_eq!(rating_for(true, 2, 3), Rating::Again);
    }

    #[test]
    fn a_new_card_answered_right() {
        let s = scheduler().review(None, None, date(2026, 10, 13), Rating::Good);
        assert_eq!(s.elapsed_days, 0);
        assert!((s.memory.stability - 2.3065).abs() < 1e-3, "{s:?}");
        assert_eq!(s.interval_days, 2);
        assert_eq!(s.due_day, date(2026, 10, 15));
    }

    #[test]
    fn intervals_are_at_least_a_day() {
        // Again on a new card has a stability of about 0.2 days: still due tomorrow.
        let s = scheduler().review(None, None, date(2026, 10, 13), Rating::Again);
        assert!(s.memory.stability < 1.0);
        assert_eq!(s.interval_days, 1);
        assert_eq!(s.due_day, date(2026, 10, 14));
    }

    #[test]
    fn a_second_review_counts_the_days_between() {
        let first = scheduler().review(None, None, date(2026, 10, 13), Rating::Good);
        let second = scheduler().review(
            Some(first.memory),
            Some(date(2026, 10, 13)),
            date(2026, 10, 15),
            Rating::Good,
        );
        assert_eq!(second.elapsed_days, 2);
        assert!(second.memory.stability > first.memory.stability);
        assert!(second.interval_days > first.interval_days);
    }

    #[test]
    fn a_lapse_shrinks_the_interval() {
        let strong = Memory {
            stability: 40.0,
            difficulty: 5.0,
        };
        let s = scheduler().review(
            Some(strong),
            Some(date(2026, 9, 1)),
            date(2026, 10, 13),
            Rating::Again,
        );
        assert!(s.memory.stability < 40.0);
        assert!(
            s.memory.stability > 1.5,
            "FSRS keeps some memory of a known word"
        );
        assert_eq!(s.interval_days, 1, "but a miss comes back tomorrow");
    }

    #[test]
    fn rating_numbers_round_trip() {
        for n in 1..=4 {
            assert_eq!(Rating::from_number(n).unwrap().number(), n);
        }
        assert_eq!(Rating::from_number(5), None);
    }
}
