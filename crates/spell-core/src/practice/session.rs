//! One sitting of practice, in memory: what comes next, the re-shows, and the summary.
//!
//! A batch is up to `session_size` words, each shown once ("first presentations", the
//! `3/20` in the statusline). Some words come back later in the batch:
//! - a word shown in **Study** comes back as **Recall** 3–7 cards later, and that
//!   Recall answer is its graded review for the day;
//! - a word I get wrong in Recall comes back 3–7 cards later one mode easier, as
//!   Study. That re-show is never graded, and it's the end of the word's run: nothing
//!   loops.
//!
//! The summary comes when nothing is left, re-shows included.

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

use super::card::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Showing {
    /// Its first time in the batch, in the mode its history gives.
    First,
    /// The Recall that follows Study.
    AfterStudy,
    /// The Study re-show after a miss.
    AfterMiss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    pub word_id: i64,
    pub showing: Showing,
}

impl Show {
    /// The mode to show it in, given the mode its history gives.
    pub fn mode(self, derived: Mode) -> Mode {
        match self.showing {
            Showing::First => derived,
            Showing::AfterStudy => Mode::Recall,
            Showing::AfterMiss => Mode::Study,
        }
    }
}

/// How a word went in this batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WordResult {
    word_id: i64,
    headword: String,
    /// The first Recall answer was right; `None` if it hasn't had one.
    first_recall: Option<bool>,
    /// My first miss in the batch: the wrong spelling, or `None` for giving up with
    /// hints.
    first_miss: Option<Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Words whose first Recall answer was right.
    pub right_first_time: usize,
    /// Words that had a Recall answer.
    pub recalled: usize,
    /// Words I got wrong at least once: the word and how I spelt it (`None`: I gave
    /// up with hints).
    pub to_watch: Vec<(String, Option<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// The batch's first presentations still to come.
    upcoming: VecDeque<Show>,
    /// Re-shows waiting, each with the card number it's due at (see `shown`).
    reshows: Vec<(usize, Show)>,
    batch_size: usize,
    /// First presentations so far in this batch.
    presented: usize,
    /// Every word this session has shown, across batches.
    seen: HashSet<i64>,
    results: Vec<WordResult>,
    /// Every card shown, re-shows included: the clock re-shows are timed by.
    shown: usize,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Starts a new batch with these words.
    pub fn start_batch(&mut self, words: &[i64]) {
        self.upcoming = words
            .iter()
            .map(|&word_id| Show {
                word_id,
                showing: Showing::First,
            })
            .collect();
        self.reshows.clear();
        self.batch_size = words.len();
        self.presented = 0;
        self.results.clear();
    }

    /// The next card, or `None` when the batch is done.
    pub fn next_show(&mut self) -> Option<Show> {
        let show = self.take_reshow().or_else(|| self.upcoming.pop_front())?;
        self.shown += 1;
        if show.showing == Showing::First {
            self.presented += 1;
            self.seen.insert(show.word_id);
        }
        Some(show)
    }

    /// Records an answer and queues the word's re-show, if it gets one.
    /// `miss` is how I spelt it when I spelt it wrong; a miss with no wrong spelling is
    /// giving up with hints.
    pub fn answered(
        &mut self,
        show: Show,
        mode: Mode,
        correct: bool,
        headword: &str,
        miss: Option<&str>,
    ) {
        let result = match self.results.iter().position(|r| r.word_id == show.word_id) {
            Some(i) => &mut self.results[i],
            None => {
                self.results.push(WordResult {
                    word_id: show.word_id,
                    headword: headword.to_string(),
                    first_recall: None,
                    first_miss: None,
                });
                self.results.last_mut().expect("just pushed")
            }
        };
        if mode.recalls() && result.first_recall.is_none() {
            result.first_recall = Some(correct);
        }
        if !correct && result.first_miss.is_none() {
            result.first_miss = Some(miss.map(str::to_string));
        }

        let again = match (show.showing, mode, correct) {
            (Showing::First, Mode::Study, _) => Some(Showing::AfterStudy),
            (Showing::First | Showing::AfterStudy, m, false) if m.recalls() => {
                Some(Showing::AfterMiss)
            }
            _ => None,
        };
        if let Some(showing) = again {
            let due = self.reshow_due(show.word_id);
            let word_id = show.word_id;
            self.reshows.push((due, Show { word_id, showing }));
        }
    }

    /// The card number a new re-show is due at: 3 to 7 cards after this one. Varied,
    /// so I can't learn where a word comes back, but deterministic, so tests can follow
    /// it. Each re-show gets a card of its own, so a run of misses can't push one
    /// another later than 7.
    fn reshow_due(&self, word_id: i64) -> usize {
        let start = (self.shown + word_id.unsigned_abs() as usize) % 5;
        (0..5)
            .map(|i| self.shown + 3 + (start + i) % 5)
            .find(|due| self.reshows.iter().all(|(d, _)| d != due))
            // Five re-shows already waiting in the next 3-7 cards: the soonest after.
            .unwrap_or_else(|| self.reshows.iter().map(|(d, _)| d + 1).max().unwrap_or(0))
    }

    /// A re-show whose card has come, or any re-show once the first presentations
    /// have run out.
    fn take_reshow(&mut self) -> Option<Show> {
        let card = self.shown + 1;
        let i = (0..self.reshows.len())
            .filter(|&i| self.reshows[i].0 <= card || self.upcoming.is_empty())
            .min_by_key(|&i| self.reshows[i].0)?;
        Some(self.reshows.remove(i).1)
    }

    /// `3/20`: first presentations so far and the batch size.
    pub fn position(&self) -> (usize, usize) {
        (self.presented, self.batch_size)
    }

    pub fn seen(&self) -> &HashSet<i64> {
        &self.seen
    }

    pub fn summary(&self) -> Summary {
        let recalled: Vec<&WordResult> = self
            .results
            .iter()
            .filter(|r| r.first_recall.is_some())
            .collect();
        Summary {
            right_first_time: recalled
                .iter()
                .filter(|r| r.first_recall == Some(true))
                .count(),
            recalled: recalled.len(),
            to_watch: self
                .results
                .iter()
                .filter_map(|r| Some((r.headword.clone(), r.first_miss.clone()?)))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a batch: `answer` gives (mode, correct) for each show. Returns the shows.
    fn play(session: &mut Session, mut answer: impl FnMut(Show) -> (Mode, bool)) -> Vec<Show> {
        let mut shows = Vec::new();
        while let Some(show) = session.next_show() {
            let (mode, correct) = answer(show);
            let miss = (!correct).then_some("typo");
            session.answered(show, mode, correct, &format!("w{}", show.word_id), miss);
            shows.push(show);
        }
        shows
    }

    #[test]
    fn study_is_followed_by_recall_three_to_seven_cards_later() {
        let mut s = Session::new();
        s.start_batch(&(1..=10).collect::<Vec<_>>());
        let shows = play(&mut s, |show| {
            let mode = if show.word_id == 1 {
                show.mode(Mode::Study)
            } else {
                Mode::Recall
            };
            (mode, true)
        });
        let again = shows
            .iter()
            .position(|s| s.word_id == 1 && s.showing == Showing::AfterStudy)
            .unwrap();
        assert!((3..=7).contains(&again), "re-shown {again} cards later");
        assert_eq!(shows.len(), 11);
        assert_eq!(s.position(), (10, 10), "re-shows don't count");
    }

    #[test]
    fn a_miss_comes_back_once_as_study() {
        let mut s = Session::new();
        s.start_batch(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let shows = play(&mut s, |show| {
            let mode = show.mode(Mode::Recall);
            (mode, show.word_id != 2) // word 2 is always wrong
        });
        let twos: Vec<Showing> = shows
            .iter()
            .filter(|s| s.word_id == 2)
            .map(|s| s.showing)
            .collect();
        assert_eq!(
            twos,
            vec![Showing::First, Showing::AfterMiss],
            "nothing loops"
        );
    }

    #[test]
    fn study_then_a_missed_recall_then_study_and_stop() {
        let mut s = Session::new();
        s.start_batch(&[1]);
        let shows = play(&mut s, |show| {
            let mode = show.mode(Mode::Study);
            (mode, mode == Mode::Study)
        });
        let kinds: Vec<Showing> = shows.iter().map(|s| s.showing).collect();
        assert_eq!(
            kinds,
            vec![Showing::First, Showing::AfterStudy, Showing::AfterMiss]
        );
    }

    #[test]
    fn the_last_card_still_gets_its_reshow() {
        let mut s = Session::new();
        s.start_batch(&[1, 2]);
        let shows = play(&mut s, |show| (show.mode(Mode::Recall), show.word_id != 2));
        assert_eq!(shows.last().unwrap().word_id, 2);
        assert_eq!(shows.last().unwrap().showing, Showing::AfterMiss);
    }

    #[test]
    fn summary_counts_the_first_recall() {
        let mut s = Session::new();
        s.start_batch(&[1, 2, 3]);
        play(&mut s, |show| match show.word_id {
            1 => (show.mode(Mode::Study), true), // Study, then a right Recall
            2 => (show.mode(Mode::Recall), false),
            _ => (show.mode(Mode::Recall), true),
        });
        let summary = s.summary();
        assert_eq!((summary.right_first_time, summary.recalled), (2, 3));
        assert_eq!(
            summary.to_watch,
            vec![("w2".to_string(), Some("typo".to_string()))]
        );
    }

    #[test]
    fn a_run_of_misses_still_comes_back_within_seven_cards() {
        let mut s = Session::new();
        s.start_batch(&(1..=20).collect::<Vec<_>>());
        let shows = play(&mut s, |show| (show.mode(Mode::Recall), show.word_id > 6));
        for word in 1..=6 {
            let first = shows.iter().position(|s| s.word_id == word).unwrap();
            let again = shows.iter().rposition(|s| s.word_id == word).unwrap();
            assert!(
                (3..=7).contains(&(again - first)),
                "word {word}: {} later",
                again - first
            );
        }
    }

    #[test]
    fn giving_up_with_hints_is_watched_without_a_spelling() {
        let mut s = Session::new();
        s.start_batch(&[1]);
        let show = s.next_show().unwrap();
        s.answered(show, Mode::Recall, false, "w1", None);
        assert_eq!(s.summary().to_watch, vec![("w1".to_string(), None)]);
    }

    #[test]
    fn a_new_batch_remembers_what_was_seen() {
        let mut s = Session::new();
        s.start_batch(&[1, 2]);
        play(&mut s, |show| (show.mode(Mode::Recall), true));
        s.start_batch(&[3]);
        assert_eq!(s.position(), (0, 1));
        assert!(s.seen().contains(&1) && s.seen().contains(&2));
    }
}
