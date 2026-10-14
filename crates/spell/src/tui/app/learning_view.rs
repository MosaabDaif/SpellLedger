//! The learning list in the app: `:learning` (or `:learn` with no word) opens it,
//! Esc and `:check` check it, `:learn` learns it, and `]s`, `[s`, `z=`, `zg` help fix
//! it. See `tui/learning.rs` for the view and `spell_core::learning` for the checks.
//!
//! The list's text lives in the ledger's `meta` table (under `learning_list`), saved
//! at every check, on closing and after learning: a killed terminal loses nothing,
//! and words still to fix are there tomorrow.

use jiff::Timestamp;
use spell_core::check;
use spell_core::learning::{self, Status};
use spell_core::practice::Selection;
use spell_core::practice::record::{Caught, Slip};
use spell_core::suggest::suggest;

use super::super::learning::Learning;
use super::App;
use super::writing_view::{Choice, Then, logged_message};
use crate::editor::Pos;

/// Where the list's text is kept, in `meta`.
const LIST_KEY: &str = "learning_list";

impl App {
    /// Opens the learning list as I left it, with `more` (from `spell learn -`) added at
    /// its end.
    pub(super) fn open_learning(&mut self, more: &str) {
        if !self.close_writing(false) {
            return;
        }
        let kept = self
            .ledger
            .meta(LIST_KEY)
            .ok()
            .flatten()
            .unwrap_or_default();
        let text = [kept.trim_end(), more.trim_end()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        self.help = None;
        self.progress = None;
        self.word = None;
        self.words = None;
        self.learning = Some(Learning::new(&text));
        self.recheck();
        self.info(
            "one word per line (word | my sentence | source) · Esc checks · :learn learns them",
        );
    }

    /// Checks the list and keeps its text in the ledger.
    pub(super) fn recheck(&mut self) {
        let mine = check::personal_words(self.ledger.conn()).unwrap_or_default();
        let Some(list) = &mut self.learning else {
            return;
        };
        let text = list.editor.text();
        match learning::check_list(
            self.ledger.conn(),
            &text,
            self.lexicon.as_ref(),
            self.options.spelling,
            &mine,
            &mut list.known,
        ) {
            Ok(entries) => list.entries = entries,
            Err(e) => return self.error(format!("could not read the ledger: {e}")),
        }
        self.keep_list(&text);
    }

    fn keep_list(&mut self, text: &str) {
        if let Err(e) = self.ledger.set_meta(LIST_KEY, text.trim_end()) {
            self.error(format!("could not write the ledger: {e}"));
        }
    }

    /// `:q` on the list: closed, kept for next time. `:q!` empties it.
    pub(super) fn close_learning(&mut self, empty: bool) {
        let Some(list) = self.learning.take() else {
            return;
        };
        let text = if empty {
            String::new()
        } else {
            list.editor.text()
        };
        self.keep_list(&text);
    }

    /// `:learn` on the list: every ready word saved; the first `learn_now` drilled now,
    /// the rest first among new words in the coming days; misspelt lines stay.
    pub(super) fn learn_list(&mut self) {
        self.recheck();
        let Some(list) = &self.learning else {
            return;
        };
        let ready = list.entries.iter().filter(|e| e.ready()).count();
        if ready == 0 {
            return self
                .error("nothing ready to learn: fix the words marked ✗ (z= suggests)".into());
        }
        let text = list.editor.text();
        let entries = list.entries.clone();
        let learnt = match learning::learn(
            self.ledger.conn_mut(),
            self.lexicon.as_ref(),
            &text,
            &entries,
            Timestamp::now(),
        ) {
            Ok(learnt) => learnt,
            Err(e) => return self.error(format!("could not write the ledger: {e}")),
        };
        self.learning = None;
        self.keep_list(&learnt.leftover);
        let now = learnt.word_ids.len().min(self.options.learn_now as usize);
        let later = learnt.word_ids.len() - now;
        let to_fix = learnt.leftover.lines().count();
        self.start_practice(Selection::Words(learnt.word_ids[..now].to_vec()));
        let mut message = format!("learning {now} now");
        if later > 0 {
            message.push_str(&format!(" · {later} saved for the coming days"));
        }
        if to_fix > 0 {
            message.push_str(&format!(" · {to_fix} to fix in :learning"));
        }
        self.info(&message);
        self.refresh_counts();
    }

    /// `]s`, `[s` on the list.
    pub(super) fn jump_to_problem(&mut self, forward: bool) {
        let Some(list) = &mut self.learning else {
            return;
        };
        match list.next_problem(list.editor.cursor().line, forward) {
            Some(line) => list.editor.set_cursor(Pos::new(line, 0)),
            None => self.info("nothing to fix"),
        }
    }

    /// `z=` on the list: suggestions for the word on the cursor's line. A number puts it
    /// in; on a misspelt word that's my slip, logged as `spell check` logs one.
    pub(super) fn suggest_on_list(&mut self) {
        let Some(list) = &self.learning else {
            return;
        };
        let line = list.editor.cursor().line;
        let Some(entry) = list.entry_at(line) else {
            return self.error("no word on this line".into());
        };
        let (items, log) = match &entry.status {
            Status::Misspelt { suggestions } => (suggestions.clone(), true),
            _ => match &self.lexicon {
                Some(lex) => (suggest(lex, &entry.typed, self.options.spelling, 9), false),
                None => (Vec::new(), false),
            },
        };
        if items.is_empty() {
            return self.info(&format!("no suggestions for {}", entry.typed));
        }
        let typed = entry.typed.clone();
        let start = list
            .editor
            .buffer()
            .line(line)
            .iter()
            .take_while(|c| c.is_whitespace())
            .count();
        let lines = self.numbered(&items);
        self.choice = Some(Choice {
            title: " z= · a number puts it in · any other key closes ",
            lines,
            items,
            then: Then::FixLine {
                line,
                start,
                typed,
                log,
            },
        });
    }

    /// A word picked from `z=` on the list.
    pub(super) fn fix_line(
        &mut self,
        line: usize,
        start: usize,
        typed: &str,
        item: &str,
        log: bool,
    ) {
        if log {
            let slip = Slip {
                target: item,
                typed,
                caught: Caught::Try,
                writing_id: None,
            };
            match self.log_slip(slip) {
                Ok(logged) => self.info(&logged_message(typed, &logged)),
                Err(e) => return self.error(format!("could not write the ledger: {e}")),
            }
        }
        if let Some(list) = &mut self.learning {
            let end = start + typed.chars().count();
            list.editor
                .replace(Pos::new(line, start), Pos::new(line, end), item);
        }
        let message = self.message.take();
        self.recheck();
        self.message = message;
        self.refresh_counts();
    }

    /// `zg` on the list: the word is fine (a name, jargon), into my dictionary.
    pub(super) fn pass_on_list(&mut self) {
        let Some(list) = &self.learning else {
            return;
        };
        let Some(entry) = list.entry_at(list.editor.cursor().line) else {
            return self.error("no word on this line".into());
        };
        let word = entry.typed.clone();
        if let Err(e) = check::add_personal_word(self.ledger.conn(), &word, Timestamp::now()) {
            return self.error(format!("could not write the ledger: {e}"));
        }
        self.recheck();
        self.info(&format!("{word}: added to my dictionary"));
    }
}

impl App {
    pub(super) fn draw_learning(
        &mut self,
        frame: &mut ratatui::Frame,
        main: ratatui::layout::Rect,
    ) {
        let typing = self.ed().mode().is_typing();
        let quiet = self.prompt.is_none() && self.popup.is_none() && self.choice.is_none();
        let area = main.inner(ratatui::layout::Margin::new(2, 1));
        let Some(list) = &mut self.learning else {
            return;
        };
        let cursor = list.render(area, frame.buffer_mut(), &self.theme, typing);
        if quiet {
            frame.set_cursor_position(cursor);
        }
    }
}
