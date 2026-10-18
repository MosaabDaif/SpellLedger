//! Practice flow: from one screen to the next, saving as it goes.
//!
//! ```text
//! Recall ──Enter──▶ right? ──yes──▶ Result ──Enter──▶ next card
//!                     └─no──▶ Retype ──right spelling──▶ Result
//! Study (look) ──Enter──▶ box ──Enter──▶ (as above; it comes back as Recall later)
//! no more cards ──▶ Summary ──Enter──▶ the next batch
//! ```
//!
//! Every answer is saved the moment Enter is pressed (see `spell_core::practice::record`).

use jiff::Timestamp;
use ratatui::text::{Line, Span};
use spell_core::align::same_letter;
use spell_core::cloze;
use spell_core::db::SqlResult;
use spell_core::grade::{self, Rules};
use spell_core::options as spelling;
use spell_core::practice::{
    self, Fill, Mode, Selection, Show, Unrated, card, queue, record, sentences,
};
use spell_core::scheduler::Scheduler;

use super::super::practice::{Practice, Screen, Shown, rating_of};
use super::super::prompt::{Prompt, PromptKind};
use super::App;
use crate::editor::Editor;

impl App {
    /// Starts practising: a new `sessions` row and the first batch.
    pub(super) fn start_practice(&mut self, selection: Selection) {
        // Practice comes to the front: the writing editor closes first (or says why not),
        // and the learning list closes, kept for next time.
        if !self.close_writing(false) {
            return;
        }
        self.close_learning(false);
        // Practice comes to the front: a list or word left open would hide it.
        self.close_overlays();
        self.test = None;
        if self.listen.take().is_some() {
            self.speaker.stop();
        }
        self.begin_session(selection);
        self.next_batch();
    }

    /// A new `sessions` row for `selection`, with nothing on screen yet.
    pub(super) fn begin_session(&mut self, selection: Selection) {
        self.end_session();
        let pack = match &selection {
            Selection::Pack(slug) => Some(slug.clone()),
            Selection::Daily => None,
            // The label being drilled (`sessions.pack`).
            Selection::Label(key) => Some(key.clone()),
            // A word I just learnt is a capture too.
            Selection::Captured { .. } | Selection::Words(_) => Some("new".to_string()),
        };
        self.practice = Practice::new(selection);
        match record::start_session(self.ledger.conn(), Timestamp::now(), pack.as_deref()) {
            Ok(id) => {
                self.practice.session_id = Some(id);
                if let Some((_, n)) = self.plan {
                    let _ = spell_core::plan::tag_session(self.ledger.conn(), id, n);
                }
            }
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
    }

    /// Records when the session ended (on quitting, or starting another).
    pub(super) fn end_session(&mut self) {
        if let Some(id) = self.practice.session_id.take()
            && let Err(e) = record::end_session(self.ledger.conn(), id, Timestamp::now())
        {
            self.error(format!("could not write the ledger: {e}"));
        }
    }

    pub(super) fn next_batch(&mut self) {
        let plan_pack = self.plan.and_then(|(_, n)| spell_core::plan::pack_of(n));
        let limits = queue::Limits {
            session_size: self.options.session_size,
            new_per_day: self.new_per_day(),
            plan_pack: plan_pack.as_deref(),
        };
        let today = self.calendar().day_of(Timestamp::now());
        let batch = queue::build(
            self.ledger.conn(),
            today,
            limits,
            &self.practice.selection,
            self.practice.session.seen(),
        );
        match batch {
            // After the word I asked to learn, the day goes on as usual.
            Ok(batch)
                if batch.words.is_empty()
                    && matches!(self.practice.selection, Selection::Words(_)) =>
            {
                self.practice.selection = Selection::Daily;
                self.next_batch();
            }
            Ok(batch) => {
                match batch.fill {
                    Fill::MoreNew => self.info(&format!(
                        "Nothing due · {} more new words, beyond today's {}",
                        batch.words.len(),
                        self.new_per_day()
                    )),
                    Fill::Weakest if !batch.words.is_empty() => {
                        self.info("Nothing due · practising your weakest words")
                    }
                    _ => {}
                }
                self.practice.session.start_batch(&batch.words);
                if batch.words.is_empty() {
                    self.practice.screen = Screen::Empty;
                } else {
                    self.next_card();
                }
            }
            Err(e) => {
                self.practice.screen = Screen::Empty;
                self.error(format!("could not read the ledger: {e}"));
            }
        }
    }

    /// Shows the next card, or the summary when the batch is done.
    pub(super) fn next_card(&mut self) {
        while let Some(show) = self.practice.session.next_show() {
            match self.load_shown(show) {
                Ok(Some(shown)) => {
                    self.practice.screen = if shown.mode == Mode::Study {
                        Screen::Look(shown)
                    } else {
                        self.open_box();
                        Screen::Answer(shown)
                    };
                    self.say_listen_card();
                    return;
                }
                // Suspended or deleted since the batch was built: skip it.
                Ok(None) => {}
                Err(e) => {
                    self.error(format!("could not read the ledger: {e}"));
                }
            }
        }
        let tomorrow = self
            .calendar()
            .day_of(Timestamp::now())
            .tomorrow()
            .expect("a date within jiff's range");
        let due_tomorrow = record::due_on(self.ledger.conn(), tomorrow).unwrap_or(0);
        self.practice.screen = Screen::Summary {
            summary: self.practice.session.summary(),
            due_tomorrow,
        };
    }

    fn load_shown(&self, show: Show) -> SqlResult<Option<Shown>> {
        let conn = self.ledger.conn();
        let Some(card) = card::load(conn, show.word_id)? else {
            return Ok(None);
        };
        if card.suspended || card::deleted(conn, show.word_id)? {
            return Ok(None);
        }
        // Listen only while speech works, and only with a sentence to say.
        let listen_after = self.can_speak().then_some(self.options.listen_after_days);
        let mut mode = show.mode(card::mode_of(conn, show.word_id, listen_after)?);
        let hidden = sentences::hidden(conn, show.word_id)?;
        let sentences = sentences::for_card(&card, self.lexicon.as_ref(), &hidden);
        if mode == Mode::Listen && sentences.is_empty() {
            mode = Mode::Recall;
        }
        Ok(Some(Shown {
            card,
            show,
            mode,
            hints: 0,
            sentences,
        }))
    }

    /// A fresh answer box, in INSERT so I can type at once.
    pub(super) fn open_box(&mut self) {
        self.editor = Editor::single_line(super::is_answer_char);
        self.pending.clear();
        self.pending_since = None;
        self.pending_typed = 0;
    }

    /// Enter (and `n`): whatever "go on" means on this screen.
    pub(super) fn go_on(&mut self) {
        let screen = std::mem::replace(&mut self.practice.screen, Screen::Empty);
        self.practice.screen = match screen {
            Screen::Look(shown) => {
                self.open_box();
                Screen::Answer(shown)
            }
            Screen::Answer(shown) => return self.check_answer(shown),
            Screen::Retype {
                shown,
                outcome,
                covered,
                looking: true,
            } => {
                self.open_box();
                Screen::Retype {
                    shown,
                    outcome,
                    covered,
                    looking: false,
                }
            }
            Screen::Retype {
                shown,
                outcome,
                covered,
                looking: false,
            } => return self.check_retype(shown, outcome, covered),
            Screen::Result { .. } => return self.next_card(),
            Screen::Summary { .. } | Screen::Empty => return self.next_batch(),
        };
    }

    fn check_answer(&mut self, shown: Shown) {
        let typed = self.editor.text();
        if typed.trim().is_empty() {
            self.practice.screen = Screen::Answer(shown);
            return self.info("type your best guess");
        }
        let answer = record::Answer {
            session_id: self.practice.session_id,
            word_id: shown.card.word_id,
            typed: &typed,
            mode: shown.mode,
            hints: shown.hint_letters(),
        };
        let outcome = match self.save(answer) {
            Ok(outcome) => outcome,
            Err(e) => {
                self.practice.screen = Screen::Answer(shown);
                return self.error(format!("could not save the answer: {e}"));
            }
        };
        self.practice.session.answered(
            shown.show,
            shown.mode,
            outcome.correct,
            &shown.card.headword,
            // Giving up with hints is a miss with no wrong spelling.
            (!outcome.verdict.is_correct()).then_some(grade::normalise(&typed).as_str()),
        );
        if outcome.unrated.is_none() && !outcome.correct {
            self.nudge_mnemonic(shown.card.word_id, &shown.card.headword);
        }
        self.plan_practised();
        self.refresh_counts();
        self.practice.screen = if outcome.verdict.is_correct() {
            Screen::Result {
                shown,
                outcome,
                retyped: false,
                suspended: false,
            }
        } else {
            // Missed twice: look at the proof, then cover it and write.
            let covered = shown.mode.recalls()
                && card::missed_twice(self.ledger.conn(), shown.card.word_id).unwrap_or(false);
            if !covered {
                self.open_box();
            }
            Screen::Retype {
                shown,
                outcome,
                covered,
                looking: covered,
            }
        };
    }

    /// A word's second miss: a nudge (it doesn't stop anything) to write a mnemonic.
    fn nudge_mnemonic(&mut self, word_id: i64, headword: &str) {
        let row: Option<(u32, bool)> = self
            .ledger
            .conn()
            .query_row(
                "SELECT misses, has_mnemonic FROM error_log WHERE word_id = ?1",
                [word_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((2, false)) = row {
            self.info(&format!(
                "{headword}: missed twice now · gm on the result screen writes a mnemonic, \
                 or a split to say as it's spelt (Wed-nes-day)"
            ));
        }
    }

    /// The retype after a miss: it must be right to go on. It's saved as an ungraded
    /// attempt, like every attempt.
    fn check_retype(&mut self, shown: Shown, outcome: practice::Outcome, covered: bool) {
        let typed = self.editor.text();
        let back = |outcome| Screen::Retype {
            shown: shown.clone(),
            outcome,
            covered,
            looking: false,
        };
        if typed.trim().is_empty() {
            self.practice.screen = back(outcome);
            return self.info("type the word to go on");
        }
        let answer = record::Answer {
            session_id: self.practice.session_id,
            word_id: shown.card.word_id,
            typed: &typed,
            // A copy of a word just shown: Study, so never graded.
            mode: Mode::Study,
            hints: 0,
        };
        if let Err(e) = self.save(answer) {
            self.error(format!("could not save the answer: {e}"));
        }
        let oxford_forms = match (&self.lexicon, self.options.spelling) {
            (Some(lex), spelling::Spelling::Oxford) => lex.oxford_forms(&shown.card.headword),
            _ => Vec::new(),
        };
        let rules = Rules {
            spelling: self.options.spelling,
            us_form: shown.card.us_form.as_deref(),
            oxford_forms: &oxford_forms,
        };
        if grade::grade(&typed, &shown.card.headword, rules).is_correct() {
            self.practice.screen = Screen::Result {
                shown,
                outcome,
                retyped: true,
                suspended: false,
            };
        } else {
            self.open_box();
            self.practice.screen = back(outcome);
            self.error("not quite: type it again".into());
        }
    }

    fn save(&mut self, answer: record::Answer) -> SqlResult<practice::Outcome> {
        let calendar = self.calendar();
        let scheduler = Scheduler::new(self.options.retention);
        let judge = record::Judge {
            now: Timestamp::now(),
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: self.options.spelling,
            lexicon: self.lexicon.as_ref(),
        };
        record::answer(self.ledger.conn_mut(), answer, judge)
    }

    /// 1–4 on the result screen: change the rating, then go on.
    pub(super) fn rate(&mut self, n: u8) {
        let Screen::Result { outcome, .. } = &self.practice.screen else {
            return self.error("1-4 change the rating on the result screen".into());
        };
        let Some(review) = outcome.review else {
            let why = match outcome.unrated {
                Some(Unrated::Study) => "study answers aren't rated",
                Some(Unrated::NotDue) => "not due yet, so this answer isn't rated",
                _ => "only the first answer each day is rated",
            };
            return self.error(why.into());
        };
        let scheduler = Scheduler::new(self.options.retention);
        match record::override_rating(self.ledger.conn_mut(), review.id, rating_of(n), &scheduler) {
            Ok(review) => {
                let when = match review.interval_days {
                    1 => "back tomorrow".to_string(),
                    days => format!("next in {days} days"),
                };
                self.info(&format!("rated {} · {when}", review.rating.name()));
                self.refresh_counts();
                self.next_card();
            }
            Err(e) => self.error(format!("could not save the rating: {e}")),
        }
    }

    /// `gm`: opens the mnemonic prompt with the word's mnemonic in it.
    /// `gm`: opens the mnemonic prompt with the word's mnemonic in it. The word is the
    /// one opened from `:words`, or else the practice card.
    pub(super) fn edit_mnemonic(&mut self) {
        let current = match (&self.word, self.shown()) {
            (Some(word), _) => Some(word.mnemonic.clone()),
            (None, Some(shown)) => Some(shown.card.mnemonic.clone()),
            (None, None) => None,
        };
        match current {
            Some(text) => {
                let text = text.unwrap_or_default();
                self.prompt = Some(Prompt::with_text(PromptKind::Mnemonic, &text));
                self.message = None;
            }
            None => self.error("no word on screen".into()),
        }
    }

    pub(super) fn save_mnemonic(&mut self, text: &str) {
        let target = match &self.word {
            Some(word) => Some(word.word_id),
            None => self.shown().map(|s| s.card.word_id),
        };
        let Some(word_id) = target else {
            return;
        };
        if let Err(e) = record::set_mnemonic(self.ledger.conn(), word_id, text) {
            return self.error(format!("could not save the mnemonic: {e}"));
        }
        let text = text.trim();
        let mnemonic = (!text.is_empty()).then(|| text.to_string());
        if let Some(word) = &mut self.word {
            word.mnemonic = mnemonic.clone();
        }
        if let Some(shown) = self.shown_mut().filter(|s| s.card.word_id == word_id) {
            shown.card.mnemonic = mnemonic;
        }
        self.info(if text.is_empty() {
            "mnemonic removed"
        } else {
            "mnemonic saved"
        });
    }

    /// `dd` on the result screen toggles suspending the word; `u` only brings the word back. A suspended word's re-show is
    /// skipped when its turn comes (see `load_shown`), so undoing keeps it.
    pub(super) fn suspend(&mut self, suspend: Option<bool>) {
        let Screen::Result {
            shown, suspended, ..
        } = &mut self.practice.screen
        else {
            return self.error("dd suspends a word on the result screen".into());
        };
        let suspend = suspend.unwrap_or(!*suspended);
        if !suspend && !*suspended {
            return self.error("nothing to undo".into());
        }
        let (word_id, headword) = (shown.card.word_id, shown.card.headword.clone());
        *suspended = suspend;
        if let Err(e) = record::set_suspended(self.ledger.conn(), word_id, suspend) {
            return self.error(format!("could not write the ledger: {e}"));
        }
        if suspend {
            self.info(&format!("suspended {headword} · u to undo"));
        } else {
            self.info(&format!("{headword} is back in practice"));
        }
        self.refresh_counts();
    }

    /// `gx`: hides the card's sentence for good (in `ledger.db`, so a rebuilt `lex.db`
    /// can't bring it back) and shows the next one in its place.
    pub(super) fn hide_sentence(&mut self) {
        let now = Timestamp::now();
        let Some(shown) = self.shown_mut() else {
            return self.error("no word on screen".into());
        };
        let Some(text) = shown.sentence().map(str::to_string) else {
            return self.error("no sentence to hide".into());
        };
        let word_id = shown.card.word_id;
        if let Err(e) = sentences::hide(self.ledger.conn(), word_id, &text, now) {
            return self.error(format!("could not write the ledger: {e}"));
        }
        let Some(shown) = self.shown_mut() else {
            return;
        };
        shown.sentences.retain(|s| *s != text);
        let left = shown.sentences.len();
        match left {
            0 => self.info("sentence hidden · none left for this word"),
            _ => self.info("sentence hidden · here's the next"),
        }
    }

    /// `<leader>h`: shows one letter more than the right start I've typed. Hints are
    /// for Recall only: Study shows the word anyway, and the retype must be mine.
    pub(super) fn hint(&mut self) {
        let typed = self.editor.text();
        let Screen::Answer(shown) = &mut self.practice.screen else {
            return self.error("hints are for Recall cards".into());
        };
        if !shown.mode.recalls() {
            return self.error("hints are for Recall cards".into());
        }
        let word: Vec<char> = shown.card.headword.chars().collect();
        let right = typed
            .chars()
            .zip(&word)
            .take_while(|(a, b)| same_letter(*a, **b))
            .count();
        // One more letter; a space or apostrophe on the way comes with it.
        let mut reveal = (right + 1).min(word.len());
        while reveal < word.len() && !word[reveal - 1].is_alphabetic() {
            reveal += 1;
        }
        shown.hints = shown.hints.max(reveal as u32);
        let half = cloze::letters(&shown.card.headword).div_ceil(2);
        if shown.hint_letters() as usize >= half {
            self.info("that's half the word: this one will count as a miss");
        }
    }

    /// `K`: the word's entry. Before I've answered, the word is hidden in it.
    pub(super) fn define(&mut self) {
        let Some(shown) = self.shown() else {
            return self.error("no word on screen".into());
        };
        let card = &shown.card;
        // Hidden until I've answered, and while a word missed twice is covered.
        let hidden = matches!(
            self.practice.screen,
            Screen::Answer(_)
                | Screen::Retype {
                    covered: true,
                    looking: false,
                    ..
                }
        );
        let gap = cloze::gap(&card.headword);
        let hide = |text: &str| {
            if hidden {
                cloze::mask(text, &card.headword, &gap)
            } else {
                text.to_string()
            }
        };
        let mut lines = vec![Line::from(Span::styled(
            if hidden {
                format!("{} letters", cloze::letters(&card.headword))
            } else {
                card.syllabled().to_string()
            },
            self.theme.heading,
        ))];
        if let Some(pos) = &card.pos {
            lines.push(Line::from(Span::styled(pos.clone(), self.theme.dim)));
        }
        for text in [card.definition.as_deref(), shown.sentence()]
            .into_iter()
            .flatten()
        {
            lines.push(Line::default());
            lines.push(Line::from(hide(text)));
        }
        self.popup = Some(lines);
    }

    /// The card on screen, if any.
    pub(super) fn shown(&self) -> Option<&Shown> {
        match &self.practice.screen {
            Screen::Look(shown) | Screen::Answer(shown) => Some(shown),
            Screen::Retype { shown, .. } | Screen::Result { shown, .. } => Some(shown),
            Screen::Summary { .. } | Screen::Empty => None,
        }
    }

    fn shown_mut(&mut self) -> Option<&mut Shown> {
        match &mut self.practice.screen {
            Screen::Look(shown) | Screen::Answer(shown) => Some(shown),
            Screen::Retype { shown, .. } | Screen::Result { shown, .. } => Some(shown),
            Screen::Summary { .. } | Screen::Empty => None,
        }
    }

    /// `:practice [pack]`.
    pub(super) fn practice_command(&mut self, args: &str) {
        let selection = match args.trim() {
            "" => Selection::Daily,
            "new" => {
                let (from, to) = self
                    .calendar()
                    .bounds(self.calendar().day_of(Timestamp::now()));
                let (from, to) = (from.as_second(), to.as_second());
                match queue::captured(self.ledger.conn(), from, to) {
                    Ok(words) if words.is_empty() => {
                        return self.info("No captures today · :add <word>");
                    }
                    Ok(_) => {
                        self.info("practising today's captures");
                        Selection::Captured { from, to }
                    }
                    Err(e) => return self.error(format!("could not read the ledger: {e}")),
                }
            }
            slug => match spell_core::packs::library().pack(slug) {
                Some(pack) => {
                    self.info(&format!("practising {}", pack.title));
                    Selection::Pack(slug.to_string())
                }
                None => return self.error(format!("no pack called {slug} (Tab lists them)")),
            },
        };
        self.start_practice(selection);
    }
}
