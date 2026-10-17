//! Capturing and browsing words in the TUI: `:add`, the `:words` list and the word
//! view opened from it.
//!
//! `:add color` asks first: "color is the US spelling: save colour instead? y/n".
//! The CLI can't ask, so it saves the British form and says so.

use jiff::Timestamp;
use ratatui::text::{Line, Span};
use spell_core::capture::{self, Capture};
use spell_core::practice::Selection;
use spell_core::words;

use super::super::help::HelpView;
use super::super::prompt::{Prompt, PromptKind};
use super::super::words::WordsList;
use super::{App, PendingAdd};
use crate::key::Key;

impl App {
    /// `:words`.
    pub(super) fn open_words(&mut self) {
        match words::list(self.ledger.conn()) {
            Ok(rows) => {
                // The list comes to the front.
                self.progress = None;
                self.words = Some(WordsList::new(rows));
            }
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }

    /// q and Esc: close what's on top. In the list, Esc first clears a search.
    pub(super) fn close_view(&mut self) {
        if self.help.take().is_some() {
            return;
        }
        if self.word.take().is_some() {
            return self.reload_words();
        }
        if self.report.take().is_some() {
            return;
        }
        if self.plan_view.is_some() {
            return self.close_plan();
        }
        if self.progress.take().is_some() {
            return;
        }
        if let Some(list) = &mut self.words {
            if list.search.take().is_some() {
                return;
            }
            self.words = None;
            // Suspending or capturing from the list may have changed the queue.
            self.refresh_counts();
        }
    }

    /// j, k, Ctrl-d … on the help page or the list, whichever is on top.
    pub(super) fn navigate(
        &mut self,
        help: impl FnOnce(&mut HelpView),
        list: impl FnOnce(&mut WordsList),
    ) {
        if let Some(view) = &mut self.help {
            help(view);
        } else if self.word.is_none()
            && let Some(words) = &mut self.words
        {
            list(words);
        }
    }

    /// Enter on the list.
    pub(super) fn open_word(&mut self) {
        let Some(id) = self
            .words
            .as_ref()
            .and_then(|l| l.selected_row())
            .map(|r| r.word_id)
        else {
            return;
        };
        match words::details(self.ledger.conn(), id) {
            Ok(Some(details)) => self.word = Some(details),
            Ok(None) => self.error("that word is gone".into()),
            Err(e) => self.error(format!("could not read the ledger: {e}")),
        }
    }

    /// `/` then `n` and `N` in the list.
    pub(super) fn search_list(&mut self, forward: bool) {
        let (Some(list), Some(query)) = (&mut self.words, &self.last_search) else {
            return self.error("no previous search".into());
        };
        let query = query.clone();
        if list.find(&query, forward) {
            list.search = Some(query.clone());
            self.info(&format!("/{query}"));
        } else {
            self.error(format!("pattern not found: {query}"));
        }
    }

    /// `K` in the list or the word view: the whole entry.
    pub(super) fn define_word(&mut self) {
        let id = match (&self.word, &self.words) {
            (Some(word), _) => word.word_id,
            (None, Some(list)) => match list.selected_row() {
                Some(row) => row.word_id,
                None => return,
            },
            (None, None) => return,
        };
        let Ok(Some(d)) = words::details(self.ledger.conn(), id) else {
            return;
        };
        let mut lines = vec![Line::from(Span::styled(
            d.syllables.clone().unwrap_or(d.headword.clone()),
            self.theme.heading,
        ))];
        if let Some(pos) = d.pos {
            lines.push(Line::from(Span::styled(pos, self.theme.dim)));
        }
        for text in [d.definition, d.captured_sentence.or(d.example)]
            .into_iter()
            .flatten()
        {
            lines.push(Line::default());
            lines.push(Line::from(text));
        }
        self.popup = Some(lines);
    }

    /// `dd` (toggle) and `u` (bring back) in the list or the word view.
    pub(super) fn suspend_listed(&mut self, suspend: Option<bool>) {
        let target = match (&self.word, &self.words) {
            (Some(word), _) => Some((word.word_id, word.headword.clone(), word.suspended)),
            (None, Some(list)) if suspend == Some(false) => list
                .last_toggled
                .and_then(|id| list.rows.iter().find(|r| r.word_id == id))
                .map(|r| (r.word_id, r.headword.clone(), r.suspended)),
            (None, Some(list)) => list
                .selected_row()
                .map(|r| (r.word_id, r.headword.clone(), r.suspended)),
            (None, None) => None,
        };
        let Some((id, headword, suspended)) = target else {
            let why = if suspend == Some(false) {
                "nothing to undo"
            } else {
                "no word here"
            };
            return self.error(why.into());
        };
        let suspend = suspend.unwrap_or(!suspended);
        if suspend == suspended {
            return self.error("nothing to undo".into());
        }
        if let Err(e) = spell_core::practice::record::set_suspended(self.ledger.conn(), id, suspend)
        {
            return self.error(format!("could not write the ledger: {e}"));
        }
        if let Some(word) = &mut self.word {
            word.suspended = suspend;
        }
        if let Some(list) = &mut self.words {
            list.last_toggled = Some(id);
        }
        self.reload_words();
        self.info(&if suspend {
            format!("suspended {headword} · u to undo")
        } else {
            format!("{headword} is back in practice")
        });
    }

    fn reload_words(&mut self) {
        if let Some(list) = &mut self.words
            && let Ok(rows) = words::list(self.ledger.conn())
        {
            list.reload(rows);
        }
    }

    /// `:add word | sentence | source`, and `:learn` (the same), which drills the word
    /// at once.
    pub(super) fn add_command(&mut self, args: &str, learn: bool) {
        let Some((word, sentence, source)) = capture::parse_add_args(args) else {
            let name = if learn { "learn" } else { "add" };
            return self.error(format!("usage: :{name} <word> [| sentence [| source]]"));
        };
        let check = capture::check(self.lexicon.as_ref(), &word, self.options.spelling);
        match check.british {
            Some(british) => {
                self.info(&format!(
                    "{word} is the US spelling: save {british} instead? y/n"
                ));
                self.confirm = Some(PendingAdd {
                    typed: word,
                    british,
                    sentence,
                    source,
                    learn,
                });
            }
            None => self.save_capture(
                &word,
                sentence.as_deref(),
                source.as_deref(),
                check.known,
                learn,
            ),
        }
    }

    /// The y/n after `:add color`. Anything but y or n cancels.
    pub(super) fn confirm_add(&mut self, pending: PendingAdd, key: Key) {
        let (word, sentence) = match key.char() {
            // The sentence says what I typed: respell it so the card can gap the word.
            Some('y' | 'Y') => (
                pending.british.clone(),
                pending
                    .sentence
                    .as_deref()
                    .map(|s| capture::respell(s, &pending.typed, &pending.british)),
            ),
            Some('n' | 'N') => (pending.typed.clone(), pending.sentence.clone()),
            _ => return self.info("not saved"),
        };
        let known = capture::check(self.lexicon.as_ref(), &word, self.options.spelling).known;
        self.save_capture(
            &word,
            sentence.as_deref(),
            pending.source.as_deref(),
            known,
            pending.learn,
        );
    }

    fn save_capture(
        &mut self,
        word: &str,
        sentence: Option<&str>,
        source: Option<&str>,
        known: Option<bool>,
        learn: bool,
    ) {
        let capture = Capture {
            word,
            sentence,
            source,
        };
        match capture::save(
            self.ledger.conn_mut(),
            self.lexicon.as_ref(),
            capture,
            Timestamp::now(),
        ) {
            Ok(saved) => {
                let notes = crate::cli::describe(&saved, known, self.lexicon.is_some());
                let verb = if saved.new { "saved" } else { "updated" };
                let mut line = format!("{verb} {}", saved.headword);
                for note in notes {
                    line.push_str(" · ");
                    line.push_str(&note);
                }
                if learn {
                    self.start_practice(Selection::Words(vec![saved.word_id]));
                } else if saved.new {
                    line.push_str(" · :practice new to study it");
                }
                self.info(&line);
                self.reload_words();
                self.refresh_counts();
            }
            Err(e) => self.error(format!("could not save {word}: {e}")),
        }
    }
}

impl App {
    /// `gs` in the word view: my own split, starting from the one saved, or else the
    /// British hyphenation patterns' guess.
    pub(super) fn edit_syllables(&mut self) {
        let Some(word) = &self.word else {
            return;
        };
        if word.origin.starts_with("builtin") {
            return self.error(words::SplitError::BuiltIn.to_string());
        }
        let guess = word
            .syllables
            .clone()
            .or_else(|| {
                self.lexicon
                    .as_ref()
                    .and_then(|l| l.syllables(&word.headword))
            })
            .unwrap_or_else(|| word.headword.clone());
        self.prompt = Some(Prompt::with_text(PromptKind::Syllables, &guess));
        self.message = None;
    }

    pub(super) fn save_syllables(&mut self, text: &str) {
        let Some(word) = &mut self.word else {
            return;
        };
        match words::set_syllables(self.ledger.conn(), word.word_id, text) {
            Ok(split) => {
                let note = match &split {
                    Some(s) => format!("syllables saved: {s}"),
                    None => "syllables removed".to_string(),
                };
                word.syllables = split;
                self.info(&note);
            }
            Err(e) => self.error(e.to_string()),
        }
    }
}
