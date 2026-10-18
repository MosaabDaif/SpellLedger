//! Speech in the app: the speak keys, Listen cards, and `:listen` (dictation).
//!
//! Without an engine or a player, speaking says why once, in one line, and nothing else
//! changes: Listen cards stay Recall, `:listen` explains, the plan skips its listening
//! block. `:test` never speaks, so every run is taken the same way.

use jiff::Timestamp;
use spell_core::dictation;
use spell_core::practice::record::{Caught, Slip};
use spell_core::tts;

use super::super::listen::ListenView;
use super::super::practice::Screen;
use super::App;
use super::writing_view::{expand_home, logged_message};
use crate::editor::Editor;
use crate::speech::Utterance;

impl App {
    /// Text-to-speech works on this machine.
    pub(super) fn can_speak(&self) -> bool {
        self.speaker.missing().is_none()
    }

    /// Says `texts` in turn, in the background, stopping what was being said. The
    /// first time there's no speech, or the first time over SSH, it says so.
    pub(super) fn speak(&mut self, texts: Vec<String>, private: bool) {
        if let Some(missing) = self.speaker.missing() {
            if !self.told_no_speech {
                self.told_no_speech = true;
                self.info(missing.message());
            }
            return;
        }
        if !self.told_ssh && std::env::var_os("SSH_CONNECTION").is_some() {
            self.told_ssh = true;
            self.info("over SSH, audio plays on the machine running spell");
        }
        self.speaker.say(Utterance {
            texts,
            speed: self.speed,
            private,
        });
    }

    /// `<leader>l`: the word on the card.
    pub(super) fn say_word(&mut self) {
        match self.shown().map(|s| s.card.headword.clone()) {
            Some(word) => self.speak(vec![word], false),
            None => self.error("no word on screen".into()),
        }
    }

    /// `<leader>s`: the card's sentence, the word in its gap.
    pub(super) fn say_sentence(&mut self) {
        match self.shown().and_then(|s| s.sentence().map(str::to_string)) {
            Some(sentence) => self.speak(vec![sentence], false),
            None => self.error("this card has no sentence".into()),
        }
    }

    /// A Listen card has just come up: the word, then the sentence.
    pub(super) fn say_listen_card(&mut self) {
        if let Screen::Answer(shown) = &self.practice.screen
            && shown.mode == spell_core::practice::Mode::Listen
            && let Some(sentence) = shown.sentence()
        {
            let texts = vec![shown.card.headword.clone(), sentence.to_string()];
            self.speak(texts, false);
        }
    }

    /// `:listen` and `:listen <file>`.
    pub(super) fn listen_command(&mut self, args: &str) {
        if let Some(missing) = self.speaker.missing() {
            return self.error(format!(":listen needs speech: {}", missing.message()));
        }
        let name = args.trim();
        let (sentences, private) = if name.is_empty() {
            match dictation::sentences(self.ledger.conn()) {
                Ok(all) => (all, false),
                Err(e) => return self.error(format!("could not read the ledger: {e}")),
            }
        } else {
            let path = expand_home(name);
            match std::fs::read_to_string(&path) {
                Ok(text) => (dictation::split(&text), true),
                Err(e) => return self.error(format!("can't read {}: {e}", path.display())),
            }
        };
        if sentences.is_empty() {
            return self.error("nothing to dictate: no sentences there".into());
        }
        if !self.close_writing(false) {
            return;
        }
        self.close_learning(false);
        self.close_overlays();
        self.test = None;
        // Mine and the built-in ones go on from where the last :listen stopped.
        let at = if private {
            0
        } else {
            self.ledger
                .meta(dictation::NEXT_KEY)
                .ok()
                .flatten()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0)
                % sentences.len()
        };
        self.listen = Some(ListenView {
            sentences,
            at,
            private,
            result: None,
            cursor: 0,
            totals: (0, 0),
        });
        // Said before the sentence, so a first-time note about speech (over SSH) wins.
        self.info("type what you hear, then Enter · Esc, then Space replays · :q ends");
        self.start_sentence();
    }

    /// A fresh box, and the sentence said.
    fn start_sentence(&mut self) {
        self.editor = Editor::single_line(|c| !c.is_control());
        self.pending.clear();
        self.pending_since = None;
        self.pending_typed = 0;
        self.replay();
    }

    /// Space: the sentence again.
    pub(super) fn replay(&mut self) {
        if let Some(view) = &self.listen {
            let (sentence, private) = (view.sentence().to_string(), view.private);
            self.speak(vec![sentence], private);
        }
    }

    /// `-` and `+`: slower or faster, for this session.
    pub(super) fn change_speed(&mut self, faster: bool) {
        self.speed = tts::step_speed(self.speed, faster);
        self.info(&format!("speed {}%", self.speed));
        if self.listen.is_some() {
            self.replay();
        }
    }

    /// Enter: score what I typed, or go on to the next sentence.
    pub(super) fn submit_listen(&mut self) {
        let Some(view) = &mut self.listen else {
            return;
        };
        if view.result.is_some() {
            view.at = (view.at + 1) % view.sentences.len();
            view.result = None;
            view.cursor = 0;
            if !view.private
                && let Err(e) = self
                    .ledger
                    .set_meta(dictation::NEXT_KEY, &view.at.to_string())
            {
                self.error(format!("could not write the ledger: {e}"));
            }
            return self.start_sentence();
        }
        let typed = self.editor.text();
        if typed.trim().is_empty() {
            return self.info("type what you hear (Esc, then Space replays it)");
        }
        let score = dictation::score(view.sentence(), &typed);
        view.totals.0 += score.total();
        view.totals.1 += score.right();
        let today = self.calendar().day_of(Timestamp::now());
        if let Err(e) = dictation::record(self.ledger.conn(), today, &score) {
            self.error(format!("could not write the ledger: {e}"));
        }
        if let Some(view) = &mut self.listen {
            view.result = Some(score);
        }
        self.message = None;
    }

    /// `]s`, `[s` on the result: the next or previous wrong word.
    pub(super) fn move_in_listen(&mut self, forward: bool) {
        let Some(view) = &mut self.listen else {
            return;
        };
        let n = view.wrong().len();
        if n == 0 {
            return self.info("no wrong words in this one");
        }
        view.cursor = if forward {
            (view.cursor + 1) % n
        } else {
            (view.cursor + n - 1) % n
        };
    }

    /// `zw` on the result: the wrong word under the cursor is my slip.
    pub(super) fn log_listen_slip(&mut self) {
        let Some(view) = &self.listen else {
            return;
        };
        let wrong = view.wrong();
        let Some(&(typed, word)) = wrong.get(view.cursor) else {
            return self.error("no wrong word to log: ]s goes to one".into());
        };
        // As written: a capital at the sentence's start is dropped as a capture's is.
        let (typed, word) = (typed.to_string(), word.to_string());
        let slip = Slip {
            target: &word,
            typed: &typed,
            caught: Caught::Listen,
            writing_id: None,
        };
        match self.log_slip(slip) {
            Ok(logged) => {
                let line = logged_message(&typed, &logged);
                self.info(&line);
            }
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
        self.refresh_counts();
    }
}
