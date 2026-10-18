//! Resume: `spell` comes back exactly where I left it, however it closed (`:q`, Ctrl-c,
//! a closed terminal, a dropped SSH session).
//!
//! The place is versioned JSON in the ledger's `meta` table, under `resume`. It's
//! written after every answer, view change and Esc (anything that changes the
//! [`App::moment`]), and while I type every few seconds, so a killed terminal loses at
//! most those seconds. What it keeps:
//! - practice: the batch (order, re-shows, results), the card on screen, its screen
//!   (Study, Recall, the retype, the result) and what I'd typed in the box. Answers are
//!   saved when given, so resuming never grades one twice. Only on the same day: a new
//!   day builds today's queue.
//! - a draft: all its text, unsaved changes too, with the cursor, mode and timer.
//! - a file (`:e`, `spell check <file>`): only its path, cursor and a hash of its text.
//!   Checked text is never stored; a file that changed since is opened fresh. Text from
//!   stdin isn't kept, so it can't come back.
//! - the learning list (its text, cursor and mode), the progress view, a `:test` card
//!   (its run is in the ledger; the box's text comes from here) and `:plan`.
//!
//! A part that can't be used (a word deleted, a file gone, an older format) is dropped,
//! said in one line, and the app starts as usual.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use spell_core::day;
use spell_core::practice::{Mode, Outcome, Selection, Session, Show, card, sentences};
use spell_core::writing;

use super::super::learning::Learning;
use super::super::practice::{Screen, Shown};
use super::super::progress::ProgressView;
use super::super::writing::{DraftPlace, Source, Writing};
use super::App;
use crate::editor::{Editor, Spot};
use crate::key::Key;

/// Where the place is kept, in `meta`.
const KEY: &str = "resume";
/// The place's format. A place in any other format is dropped.
const VERSION: u32 = 1;
/// While I type, a change is saved at most this long after the first unsaved key.
const TYPING_DELAY: Duration = Duration::from_secs(3);

#[derive(Serialize, Deserialize)]
struct Place {
    version: u32,
    practice: Option<PracticePlace>,
    writing: Option<WritingPlace>,
    learning: Option<ListPlace>,
    progress: Option<ProgressView>,
    /// A `:test` card: its run, and what I'd typed (the word is the run's next).
    #[serde(default)]
    test: Option<TestPlace>,
    /// `:plan`, with the block under the cursor.
    #[serde(default)]
    plan: Option<usize>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct TestPlace {
    run: i64,
    answer: BoxPlace,
}

#[derive(Serialize, Deserialize)]
pub(super) struct PracticePlace {
    /// The day it was saved on (`day::key`, turning at `day_starts`).
    day: String,
    selection: Selection,
    session: Session,
    screen: ScreenPlace,
}

/// The practice screen. The card's word comes back from the ledger; what was on screen
/// (its mode, hints, which sentence) comes from here.
#[derive(Serialize, Deserialize)]
enum ScreenPlace {
    Look(CardPlace),
    Answer(CardPlace, BoxPlace),
    Retype {
        card: CardPlace,
        outcome: Outcome,
        covered: bool,
        looking: bool,
        answer: BoxPlace,
    },
    Result {
        card: CardPlace,
        outcome: Outcome,
        retyped: bool,
        suspended: bool,
    },
    Summary,
    Empty,
}

#[derive(Serialize, Deserialize)]
struct CardPlace {
    show: Show,
    /// The word as it was shown: an edited word isn't the same card.
    headword: String,
    mode: Mode,
    hints: u32,
    /// Reviews when it was shown, which picks its sentence.
    reps: u32,
}

/// An answer box: what I'd typed, and where.
#[derive(Serialize, Deserialize)]
struct BoxPlace {
    text: String,
    spot: Spot,
}

#[derive(Serialize, Deserialize)]
pub(super) enum WritingPlace {
    Draft(DraftPlace),
    File {
        path: PathBuf,
        /// The text as I last opened or saved it, hashed (see `Writing::saved_hash`).
        hash: String,
        spot: Spot,
        close_quits: bool,
    },
}

#[derive(Serialize, Deserialize)]
pub(super) struct ListPlace {
    text: String,
    spot: Spot,
}

/// What came back, and what couldn't: the command line's one line.
#[derive(Default)]
pub(super) struct Resumed {
    parts: Vec<String>,
    notes: Vec<String>,
}

impl Resumed {
    /// `resumed: practice 7/20 · draft`, then anything dropped.
    pub(super) fn message(&self) -> Option<String> {
        let mut line = Vec::new();
        if !self.parts.is_empty() {
            line.push(format!("resumed: {}", self.parts.join(" · ")));
        }
        line.extend(self.notes.iter().cloned());
        (!line.is_empty()).then(|| line.join(" · "))
    }
}

impl App {
    /// The place saved last time, or `None`. A place that can't be read is dropped,
    /// with a note.
    pub(super) fn saved_place(&self, resumed: &mut Resumed) -> Option<PlaceParts> {
        let text = self.ledger.meta(KEY).ok().flatten()?;
        let value: serde_json::Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => {
                resumed
                    .notes
                    .push("couldn't read where you left off: starting afresh".into());
                return None;
            }
        };
        if value.get("version").and_then(|v| v.as_u64()) != Some(u64::from(VERSION)) {
            resumed
                .notes
                .push("where you left off was saved by another version: starting afresh".into());
            return None;
        }
        match serde_json::from_value::<Place>(value) {
            Ok(place) => Some(PlaceParts {
                practice: place.practice,
                views: Views {
                    writing: place.writing,
                    learning: place.learning,
                    progress: place.progress,
                    test: place.test,
                    plan: place.plan,
                },
            }),
            Err(_) => {
                resumed
                    .notes
                    .push("couldn't read where you left off: starting afresh".into());
                None
            }
        }
    }

    /// Practice as I left it, if it was today. False if there was nothing to resume
    /// (the caller starts the daily queue).
    pub(super) fn resume_practice(
        &mut self,
        saved: Option<PracticePlace>,
        resumed: &mut Resumed,
    ) -> bool {
        let Some(saved) = saved else {
            return false;
        };
        let today = day::key(self.calendar().day_of(Timestamp::now()));
        if saved.day != today {
            resumed.notes.push("a new day: today's queue".into());
            return false;
        }
        self.begin_session(saved.selection);
        self.practice.session = saved.session;
        let gone = |resumed: &mut Resumed| {
            resumed
                .notes
                .push("the card you left was changed or deleted: on to the next".into());
        };
        match saved.screen {
            ScreenPlace::Look(card) => match self.card_back(&card, false) {
                Some(shown) => self.practice.screen = Screen::Look(shown),
                None => {
                    gone(resumed);
                    self.next_card();
                }
            },
            ScreenPlace::Answer(card, answer) => match self.card_back(&card, false) {
                Some(shown) => {
                    self.box_back(&answer);
                    self.practice.screen = Screen::Answer(shown);
                }
                None => {
                    gone(resumed);
                    self.next_card();
                }
            },
            ScreenPlace::Retype {
                card,
                outcome,
                covered,
                looking,
                answer,
            } => match self
                .card_back(&card, false)
                .filter(|_| self.answer_kept(&card, &outcome))
            {
                Some(shown) => {
                    if !looking {
                        self.box_back(&answer);
                    }
                    self.practice.screen = Screen::Retype {
                        shown,
                        outcome,
                        covered,
                        looking,
                    };
                }
                None => {
                    gone(resumed);
                    self.next_card();
                }
            },
            ScreenPlace::Result {
                card,
                outcome,
                retyped,
                suspended,
            } => match self
                .card_back(&card, suspended)
                .filter(|_| self.answer_kept(&card, &outcome))
            {
                Some(shown) => {
                    self.practice.screen = Screen::Result {
                        shown,
                        outcome,
                        retyped,
                        suspended,
                    }
                }
                None => {
                    gone(resumed);
                    self.next_card();
                }
            },
            // With the batch done, the next card is its summary.
            ScreenPlace::Summary => self.next_card(),
            ScreenPlace::Empty => self.next_batch(),
        }
        let (n, of) = self.practice.session.position();
        resumed.parts.push(if of == 0 {
            "practice".into()
        } else {
            format!("practice {n}/{of}")
        });
        true
    }

    /// The draft or file, the learning list and the progress view, as I left them.
    pub(super) fn resume_views(&mut self, views: Views, resumed: &mut Resumed) {
        match views.writing {
            Some(WritingPlace::Draft(draft)) => self.draft_back(draft, resumed),
            Some(WritingPlace::File {
                path,
                hash,
                spot,
                close_quits,
            }) => self.file_back(path, &hash, spot, close_quits, resumed),
            None => {}
        }
        if let Some(list) = views.learning {
            let mut editor = Editor::multi_line(&list.text);
            editor.return_to(list.spot);
            self.learning = Some(Learning::with_editor(editor));
            self.recheck();
            resumed.parts.push("learning list".into());
        }
        if let Some(view) = views.progress {
            self.show_progress(view);
            resumed.parts.push(view.span.name().into());
        }
        if let Some(saved) = views.test
            && self.writing.is_none()
        {
            match spell_core::test::unfinished(self.ledger.conn()) {
                Ok(Some(run)) if run == saved.run => {
                    self.next_test_word(run, None);
                    if let Some(test) = &self.test {
                        resumed.parts.push(format!(
                            "test {}/{}",
                            test.answered + 1,
                            spell_core::test::SIZE
                        ));
                        self.box_back(&saved.answer);
                    }
                }
                _ => resumed.notes.push("that test is over: not resumed".into()),
            }
        }
        if let Some(cursor) = views.plan
            && self.plan.is_some()
        {
            self.open_plan();
            if let Some(view) = &mut self.plan_view {
                view.cursor = cursor.min(4);
            }
            resumed.parts.push("plan".into());
        }
    }

    fn draft_back(&mut self, draft: DraftPlace, resumed: &mut Resumed) {
        let now = Timestamp::now();
        let checked = draft.checked;
        let mut draft = draft;
        let saved = match writing::reopen(self.ledger.conn(), draft.id) {
            Ok(Some(saved)) => saved,
            // Its row is gone, but never the text: a new draft holds it, unsaved.
            Ok(None) | Err(_) => {
                let today = self.calendar().day_of(now);
                match writing::start(
                    self.ledger.conn(),
                    writing::Kind::Draft,
                    "",
                    draft.targets,
                    now,
                    today,
                ) {
                    Ok(Some(id)) => draft.id = id,
                    _ => {
                        resumed
                            .notes
                            .push("couldn't reopen your draft in the ledger".into());
                        return;
                    }
                }
                String::new()
            }
        };
        self.writing = Some(Writing::from_place(draft, saved, now));
        if checked && self.lexicon.is_some() {
            self.run_pass();
        }
        resumed.parts.push("draft".into());
    }

    fn file_back(
        &mut self,
        path: PathBuf,
        hash: &str,
        spot: Spot,
        close_quits: bool,
        resumed: &mut Resumed,
    ) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                resumed.notes.push(format!("{name} is gone: not reopened"));
                return;
            }
        };
        self.open_text(Some(path), &text, close_quits);
        let Some(writing) = &mut self.writing else {
            return;
        };
        if writing.saved_hash() == hash {
            writing.editor.return_to(spot);
            resumed.parts.push(name);
        } else {
            resumed
                .notes
                .push(format!("{name} changed since you left: opened fresh"));
        }
    }

    /// The card on screen again: from the ledger, as it was shown. `None` if the word
    /// is gone, suspended (unless the result screen had just suspended it) or edited.
    fn card_back(&self, saved: &CardPlace, suspended: bool) -> Option<Shown> {
        let conn = self.ledger.conn();
        let mut card = card::load(conn, saved.show.word_id).ok()??;
        if (card.suspended && !suspended)
            || card.headword != saved.headword
            || card::deleted(conn, card.word_id).unwrap_or(true)
        {
            return None;
        }
        let hidden = sentences::hidden(conn, card.word_id).ok()?;
        let sentences = sentences::for_card(&card, self.lexicon.as_ref(), &hidden);
        card.reps = saved.reps;
        // A Listen card without speech now is a Recall card.
        let mode = match saved.mode {
            Mode::Listen if !self.can_speak() => Mode::Recall,
            mode => mode,
        };
        Some(Shown {
            card,
            show: saved.show,
            mode,
            hints: saved.hints,
            sentences,
        })
    }

    /// The answer the screen shows is still in the ledger, for this word.
    fn answer_kept(&self, card: &CardPlace, outcome: &Outcome) -> bool {
        self.ledger
            .conn()
            .query_row(
                "SELECT word_id, typed FROM attempts WHERE id = ?1",
                [outcome.attempt_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .is_ok_and(|(word_id, typed)| word_id == card.show.word_id && typed == outcome.typed)
    }

    /// A fresh answer box with what I'd typed in it, the cursor where it was.
    fn box_back(&mut self, saved: &BoxPlace) {
        self.open_box();
        for c in saved.text.chars() {
            self.editor.handle(Key::plain(c));
        }
        self.editor.return_to(saved.spot);
    }

    // Saving.

    /// After a key or a paste: saves at once if the moment changed (an answer, a view,
    /// a mode), else within a few seconds.
    pub(super) fn note_change(&mut self, now: Instant) {
        if self.quit {
            return;
        }
        // Speech that failed in the background says so at the next key.
        if let Some(failure) = self.speaker.take_failure() {
            self.error(format!("speech: {failure}"));
        }
        if self.moment() != self.place_moment {
            self.save_place();
        } else if self.place_due.is_none() {
            self.place_due = Some(now + TYPING_DELAY);
        }
    }

    /// When a change waiting to be saved is due.
    pub fn place_deadline(&self) -> Option<Instant> {
        self.place_due
    }

    /// Saves the place if a change is due by `now`.
    pub(super) fn save_if_due(&mut self, now: Instant) {
        if self.place_due.is_some_and(|due| now >= due) && !self.quit {
            self.save_place();
        }
    }

    /// Writes where I am into the ledger, if it changed.
    pub(super) fn save_place(&mut self) {
        self.place_due = None;
        self.place_moment = self.moment();
        let json = match serde_json::to_string(&self.place()) {
            Ok(json) => json,
            Err(e) => return self.error(format!("could not save where you are: {e}")),
        };
        if json == self.place_written {
            return;
        }
        match self.ledger.set_meta(KEY, &json) {
            Ok(()) => self.place_written = json,
            Err(e) => self.error(format!("could not save where you are: {e}")),
        }
    }

    /// What's on screen, in a few words: when it changes, the place is saved at once.
    fn moment(&self) -> String {
        let shown = self.shown().map(|s| s.card.word_id);
        let progress = self
            .progress
            .as_ref()
            .map(|(v, _)| (v.span, v.panel, v.slip, v.offender, v.scroll));
        let test = self.test.as_ref().map(|t| (t.run, t.answered));
        let plan = self
            .plan_view
            .as_ref()
            .map(|v| (v.cursor, v.rule.is_some()));
        format!(
            "{:?} {shown:?} {:?} {} {} {progress:?} {test:?} {plan:?} {} {:?}",
            std::mem::discriminant(&self.practice.screen),
            self.practice.session.position(),
            self.writing.is_some(),
            self.learning.is_some(),
            self.report.is_some(),
            self.ed().mode(),
        )
    }

    fn place(&self) -> Place {
        let now = Timestamp::now();
        let card = |shown: &Shown| CardPlace {
            show: shown.show,
            headword: shown.card.headword.clone(),
            mode: shown.mode,
            hints: shown.hints,
            reps: shown.card.reps,
        };
        let answer = || BoxPlace {
            text: self.editor.text(),
            spot: self.editor.spot(),
        };
        let screen = match &self.practice.screen {
            Screen::Look(shown) => ScreenPlace::Look(card(shown)),
            Screen::Answer(shown) => ScreenPlace::Answer(card(shown), answer()),
            Screen::Retype {
                shown,
                outcome,
                covered,
                looking,
            } => ScreenPlace::Retype {
                card: card(shown),
                outcome: outcome.clone(),
                covered: *covered,
                looking: *looking,
                answer: answer(),
            },
            Screen::Result {
                shown,
                outcome,
                retyped,
                suspended,
            } => ScreenPlace::Result {
                card: card(shown),
                outcome: outcome.clone(),
                retyped: *retyped,
                suspended: *suspended,
            },
            Screen::Summary { .. } => ScreenPlace::Summary,
            Screen::Empty => ScreenPlace::Empty,
        };
        let writing = self.writing.as_ref().and_then(|w| match &w.source {
            Source::Draft { .. } => w.draft_place(now).map(WritingPlace::Draft),
            Source::File { path, .. } => Some(WritingPlace::File {
                path: path.clone(),
                hash: w.saved_hash(),
                spot: w.editor.spot(),
                close_quits: w.close_quits,
            }),
            Source::Stdin { .. } => None,
        });
        Place {
            version: VERSION,
            practice: Some(PracticePlace {
                day: day::key(self.calendar().day_of(now)),
                selection: self.practice.selection.clone(),
                session: self.practice.session.clone(),
                screen,
            }),
            writing,
            learning: self.learning.as_ref().map(|list| ListPlace {
                text: list.editor.text(),
                spot: list.editor.spot(),
            }),
            progress: self.progress.as_ref().map(|(view, _)| *view),
            test: self.test.as_ref().map(|test| TestPlace {
                run: test.run,
                answer: answer(),
            }),
            plan: self.plan_view.as_ref().map(|view| view.cursor),
        }
    }
}

/// A saved place, split into what `App::new` restores separately.
pub(super) struct PlaceParts {
    pub practice: Option<PracticePlace>,
    pub views: Views,
}

pub(super) struct Views {
    writing: Option<WritingPlace>,
    learning: Option<ListPlace>,
    progress: Option<ProgressView>,
    test: Option<TestPlace>,
    plan: Option<usize>,
}
