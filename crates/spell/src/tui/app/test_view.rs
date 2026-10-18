//! `:test` in the app: the run's cards, its writing task, and the report. See
//! `spell_core::test` for what's stored and `tui/test.rs` for the screens.
//!
//! The writing task is the writing editor with the run attached: `:q` (or `:wq`, `:x`)
//! ends it and the test. Anything else that would close it (`:practice`, `:draft`) is
//! refused, and quitting the app keeps it open for next time.

use jiff::Timestamp;
use spell_core::practice::card;
use spell_core::practice::record::{self, Judge};
use spell_core::scheduler::Scheduler;
use spell_core::test::{self, PROMPT};
use spell_core::writing;

use super::super::test::{ReportView, TestView};
use super::super::writing::Writing;
use super::App;

impl App {
    /// `:test` and `:test report`.
    pub(super) fn test_command(&mut self, args: &str) {
        match args.trim() {
            "" => self.take_test(),
            "report" => self.open_report(None, "Test report".into()),
            other => self.error(format!("usage: :test, or :test report (not {other})")),
        }
    }

    /// Starts a run, or carries on with the one I left.
    pub(super) fn take_test(&mut self) {
        if self.test_writing().is_some() {
            return self.info(PROMPT);
        }
        if !self.close_writing(false) {
            return;
        }
        self.close_learning(false);
        self.close_overlays();
        // The test is silent: dictation stops.
        if self.listen.take().is_some() {
            self.speaker.stop();
        }
        let conn = self.ledger.conn();
        let (run, again) = match test::unfinished(conn) {
            Ok(Some(run)) => {
                if let Some(n) = self.plan_test_day() {
                    let _ = test::claim_for_plan(conn, run, n);
                }
                (run, true)
            }
            Ok(None) => match test::start(conn, Timestamp::now(), self.plan_test_day()) {
                Ok(run) => (run, false),
                Err(e) => return self.error(format!("could not write the ledger: {e}")),
            },
            Err(e) => return self.error(format!("could not read the ledger: {e}")),
        };
        self.next_test_word(run, None);
        if self.test.is_some() {
            self.info(if again {
                "back to your test · Enter answers · the misses come at the end"
            } else {
                "the test: 100 words, then 300 words of writing · no hints, no K"
            });
        }
    }

    /// The run's next word, or its writing task once every word is answered.
    pub(super) fn next_test_word(&mut self, run: i64, last: Option<bool>) {
        let list = match test::words(self.ledger.conn_mut()) {
            Ok(list) => list,
            Err(e) => return self.error(format!("could not read the ledger: {e}")),
        };
        let answered = test::answered(self.ledger.conn(), run).unwrap_or_default();
        let next = list.into_iter().find(|w| !answered.contains(&w.word_id));
        let Some(word) = next else {
            self.test = None;
            return self.start_test_writing(run);
        };
        match card::load(self.ledger.conn(), word.word_id) {
            Ok(Some(card)) => {
                self.test = Some(TestView {
                    run,
                    word,
                    card,
                    answered: answered.len(),
                    last,
                });
                self.open_box();
            }
            Ok(None) => self.error(format!(
                "{} has no card: the test can't go on",
                word.headword
            )),
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }

    /// Enter on a test card: measured, and on to the next.
    pub(super) fn submit_test(&mut self) {
        let Some(view) = &self.test else {
            return;
        };
        let typed = self.editor.text();
        if typed.trim().is_empty() {
            return self.info("type your best guess");
        }
        let (run, word_id) = (view.run, view.word.word_id);
        let calendar = self.calendar();
        let scheduler = Scheduler::new(self.options.retention);
        let judge = Judge {
            now: Timestamp::now(),
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: self.options.spelling,
            lexicon: self.lexicon.as_ref(),
        };
        match record::measure(self.ledger.conn_mut(), run, word_id, &typed, judge) {
            Ok(measured) => {
                self.plan_practised();
                self.refresh_counts();
                self.message = None;
                self.next_test_word(run, Some(measured.correct));
            }
            Err(e) => self.error(format!("could not save the answer: {e}")),
        }
    }

    /// The writing task: a new one, or the one I'd started.
    fn start_test_writing(&mut self, run: i64) {
        let now = Timestamp::now();
        let conn = self.ledger.conn();
        let task = match test::writing(conn, run) {
            Ok(Some((_, true))) => return self.end_test(run),
            Ok(Some((id, false))) => {
                writing::reopen(conn, id).map(|body| (id, body.unwrap_or_default()))
            }
            Ok(None) => {
                let today = self.calendar().day_of(now);
                test::start_writing(conn, run, now, today).map(|id| (id, String::new()))
            }
            Err(e) => Err(e),
        };
        match task {
            Ok((id, body)) => {
                self.show_writing(Writing::test_task(run, id, &body, now));
                self.info(PROMPT);
            }
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
    }

    /// The run's writing task, if that's what the editor holds.
    pub(super) fn test_writing(&self) -> Option<i64> {
        self.writing.as_ref().and_then(|w| w.test_run)
    }

    /// The writing task is measured: the run is done. The report shows how it went,
    /// and day 14's ends the plan.
    pub(super) fn end_test(&mut self, run: i64) {
        let now = Timestamp::now();
        if let Err(e) = test::finish(self.ledger.conn(), run, now) {
            return self.error(format!("could not write the ledger: {e}"));
        }
        let mut title = "Test done".to_string();
        let plan_day: Option<u32> = self
            .ledger
            .conn()
            .query_row("SELECT plan_day FROM sessions WHERE id = ?1", [run], |r| {
                r.get(0)
            })
            .ok()
            .flatten();
        if let (Some(14), Some((plan, _))) = (plan_day, self.plan) {
            if let Err(e) = spell_core::plan::finish(self.ledger.conn(), plan, now) {
                self.error(format!("could not write the ledger: {e}"));
            }
            title = "The 14-day plan is done: back to everyday practice".into();
        }
        self.refresh_counts();
        self.open_report(Some(run), title);
    }

    /// The report, with `run`'s misses (the latest finished run's when `None`).
    pub(super) fn open_report(&mut self, run: Option<i64>, title: String) {
        let conn = self.ledger.conn();
        let runs = match test::report(conn) {
            Ok(runs) => runs,
            Err(e) => return self.error(format!("could not read the ledger: {e}")),
        };
        let misses = run
            .or(runs.last().map(|r| r.id))
            .map(|run| test::misses(conn, run).unwrap_or_default())
            .unwrap_or_default();
        self.report = Some(ReportView {
            runs,
            misses,
            title,
            scroll: 0,
            height: 1,
        });
    }

    pub(super) fn scroll_report(&mut self, by: impl FnOnce(&ReportView) -> isize) {
        if let Some(report) = &mut self.report {
            let n = by(report);
            report.scroll_by(n);
        }
    }
}
