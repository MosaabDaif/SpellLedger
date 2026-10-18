//! The 14-day plan in the app: `:plan start`, `:plan stop`, `:plan`, the rule card,
//! and the minutes each block gets. See `spell_core::plan`.
//!
//! Minutes are active time: each gap between keys of up to a minute counts for the
//! block whose view was on screen, kept in memory and added to `daily` every 15
//! seconds, on a change of block and on quitting.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use spell_core::packs;
use spell_core::plan::{self, Block, Pattern};
use spell_core::practice::Selection;
use spell_core::progress::{self, Span};

use super::super::plan::{PlanView, RuleCard};
use super::super::writing::Source;
use super::App;

/// A longer gap between keys is time away.
const IDLE: Duration = Duration::from_secs(60);
/// How much time builds up before it's written.
const FLUSH_SECS: f64 = 15.0;

impl App {
    /// `:plan`, `:plan start`, `:plan stop`.
    pub(super) fn plan_command(&mut self, args: &str) {
        let now = Timestamp::now();
        let today = self.calendar().day_of(now);
        match args.trim() {
            "" if self.plan.is_none() => {
                self.error("no plan running: :plan start begins the 14 days".into())
            }
            "" => self.open_plan(),
            "start" => match plan::start(self.ledger.conn(), now, today) {
                Ok(Some(_)) => {
                    self.refresh_counts();
                    self.open_plan();
                    self.info("day 1 of 14: today is a test day · Enter starts a block");
                }
                Ok(None) => self.error("a plan is already running: :plan shows today".into()),
                Err(e) => self.error(format!("could not write the ledger: {e}")),
            },
            "stop" => match plan::stop(self.ledger.conn(), now) {
                Ok(true) => {
                    self.plan_view = None;
                    self.refresh_counts();
                    self.info("plan stopped: back to everyday practice");
                }
                Ok(false) => self.error("no plan running".into()),
                Err(e) => self.error(format!("could not write the ledger: {e}")),
            },
            other => self.error(format!("usage: :plan [start|stop] (not {other})")),
        }
    }

    /// Today's blocks.
    pub(super) fn open_plan(&mut self) {
        let Some((_, n)) = self.plan else {
            return;
        };
        self.flush_time();
        let today = self.calendar().day_of(Timestamp::now());
        let seconds = plan::seconds(self.ledger.conn(), today).unwrap_or_default();
        let pattern = plan::pattern(n);
        let pattern_name = match &pattern {
            Pattern::Test => "the test".to_string(),
            Pattern::Pack(slug) => packs::library()
                .pack(slug)
                .map(|p| p.title.clone())
                .unwrap_or_else(|| slug.clone()),
            Pattern::TopSlip => "my most frequent slip".to_string(),
        };
        let cursor = self.plan_view.as_ref().map_or(0, |v| v.cursor);
        self.plan_view = Some(PlanView {
            n,
            pattern,
            pattern_name,
            seconds,
            listening: self.can_speak(),
            cursor,
            rule: None,
        });
    }

    pub(super) fn move_in_plan(&mut self, n: isize) {
        if let Some(view) = &mut self.plan_view {
            view.move_by(n);
        }
    }

    /// q in the plan: off the rule card, else the plan closes.
    pub(super) fn close_plan(&mut self) {
        match &mut self.plan_view {
            Some(view) if view.rule.is_some() => view.rule = None,
            _ => self.plan_view = None,
        }
    }

    /// Enter on a block: start it. The pattern shows its rule card first.
    pub(super) fn start_block(&mut self) {
        let Some(view) = &self.plan_view else {
            return;
        };
        if let Some(card) = &view.rule {
            let then = card.then.clone();
            self.plan_view = None;
            return self.start_practice(then);
        }
        match view.block() {
            Block::Reviews => {
                self.plan_view = None;
                self.start_practice(Selection::Daily);
            }
            Block::Pattern => match view.pattern.clone() {
                Pattern::Test => {
                    self.plan_view = None;
                    self.take_test();
                }
                Pattern::Pack(slug) => {
                    let card = pack_card(&slug);
                    if let Some(view) = &mut self.plan_view {
                        view.rule = card;
                    }
                }
                Pattern::TopSlip => match self.top_slip_card() {
                    Some(card) => {
                        if let Some(view) = &mut self.plan_view {
                            view.rule = Some(card);
                        }
                    }
                    None => self.info("no slips yet: practise first, and they show here"),
                },
            },
            Block::Listening => match self.speaker.missing() {
                None => {
                    self.plan_view = None;
                    self.listen_command("");
                }
                Some(missing) => self.info(&format!("skipped: {}", missing.message())),
            },
            Block::Writing => {
                self.plan_view = None;
                self.draft_command("15m");
            }
            Block::Log => self.info(
                "log errors from your own writing: :e <file> (or spell check <file>), \
                 then zw on each slip · :try <word> when unsure",
            ),
        }
    }

    /// Day 13's card: my most frequent slip, its tip, and two words from its pack.
    fn top_slip_card(&self) -> Option<RuleCard> {
        let today = self.calendar().day_of(Timestamp::now());
        let p =
            progress::progress(self.ledger.conn(), today, Span::All, self.new_per_day()).ok()?;
        let (label, _) = p.slips.first()?;
        let info = label.info();
        let mut card = pack_card(info.pack).unwrap_or(RuleCard {
            title: String::new(),
            rule: String::new(),
            examples: Vec::new(),
            then: Selection::Daily,
        });
        card.title = format!("Your most frequent slip: {}", info.name);
        card.rule = info.tip.to_string();
        card.then = Selection::Label(info.key.to_string());
        Some(card)
    }

    /// The plan running and today's day of it, read again (after an answer, `:plan`).
    pub(super) fn refresh_plan(&mut self) {
        let today = self.calendar().day_of(Timestamp::now());
        let conn = self.ledger.conn();
        self.plan = plan::running(conn)
            .ok()
            .flatten()
            .and_then(|p| plan::day(conn, p, today).ok().map(|n| (p, n)));
    }

    /// I practised: the plan's day moves on, the first time on a new day.
    pub(super) fn plan_practised(&mut self) {
        let Some((p, _)) = self.plan else {
            return;
        };
        let today = self.calendar().day_of(Timestamp::now());
        match plan::practised(self.ledger.conn(), p, today) {
            Ok(n) => self.plan = Some((p, n)),
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
    }

    /// The day's plan number for a test run, when today's pattern is the test.
    pub(super) fn plan_test_day(&self) -> Option<u32> {
        self.plan
            .map(|(_, n)| n)
            .filter(|&n| plan::pattern(n) == Pattern::Test)
    }

    /// `new_per_day`, raised to at least 15 while a plan runs.
    pub(super) fn new_per_day(&self) -> u32 {
        match self.plan {
            Some(_) => self.options.new_per_day.max(plan::NEW_PER_DAY),
            None => self.options.new_per_day,
        }
    }

    /// The block the screen belongs to, if any.
    fn current_block(&self) -> Option<Block> {
        if self.overlay().is_some() {
            return None;
        }
        if let Some(writing) = &self.writing {
            return Some(match writing.source {
                // The test stands in for the pattern block on its days.
                _ if writing.test_run.is_some() => Block::Pattern,
                Source::Draft { .. } => Block::Writing,
                Source::File { .. } | Source::Stdin { .. } => Block::Log,
            });
        }
        if self.learning.is_some() {
            return None;
        }
        if self.test.is_some() {
            return Some(Block::Pattern);
        }
        if self.listen.is_some() {
            return Some(Block::Listening);
        }
        if self.choice.is_some() {
            return Some(Block::Log);
        }
        Some(match self.practice.selection {
            Selection::Pack(_) | Selection::Label(_) => Block::Pattern,
            Selection::Daily | Selection::Captured { .. } | Selection::Words(_) => Block::Reviews,
        })
    }

    /// Before a key: the time since the last one goes to the block that was on screen.
    pub(super) fn track_time(&mut self, now: Instant) {
        if let (Some(last), Some(_)) = (self.last_key, self.time_block) {
            let gap = now.saturating_duration_since(last);
            if gap <= IDLE {
                self.time_secs += gap.as_secs_f64();
            }
        }
        let block = self.current_block();
        if block != self.time_block || self.time_secs >= FLUSH_SECS {
            self.flush_time();
        }
        self.time_block = block;
        self.last_key = Some(now);
    }

    /// Writes the whole seconds built up; the fraction waits for the next.
    pub(super) fn flush_time(&mut self) {
        let Some(block) = self.time_block else {
            self.time_secs = 0.0;
            return;
        };
        let whole = self.time_secs.floor();
        if whole < 1.0 {
            return;
        }
        let today = self.calendar().day_of(Timestamp::now());
        match plan::add_seconds(self.ledger.conn(), today, block, whole as u32) {
            Ok(()) => self.time_secs -= whole,
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
    }
}

/// A pack's rule card: its title, its rule and its first two words with examples.
fn pack_card(slug: &str) -> Option<RuleCard> {
    let library = packs::library();
    let pack = library.pack(slug)?;
    let examples = pack
        .words
        .iter()
        .filter_map(|w| library.word(w))
        .take(2)
        .map(|w| (w.headword.clone(), w.example.clone()))
        .collect();
    Some(RuleCard {
        title: pack.title.clone(),
        rule: pack.rule.clone(),
        examples,
        then: Selection::Pack(slug.to_string()),
    })
}
