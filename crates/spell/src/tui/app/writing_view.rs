//! The writing editor in the app: `:draft`, `:e`, `:w`, `:q`, `:check`, and the check
//! keys `]s`, `[s`, `z=`, `zg` and `zw`.
//!
//! Every editor session is measured when it closes (see `spell_core::writing`): its
//! prose words and the distinct words flagged or logged, for errors per 100 words.

use std::path::PathBuf;

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use spell_core::check::{self, Kind, prose};
use spell_core::db::SqlResult;
use spell_core::practice::record::{self, Caught, Logged, Slip};
use spell_core::scheduler::Scheduler;
use spell_core::suggest::suggest;
use spell_core::writing::{self, Targets};

use super::super::commands::Command;
use super::super::prompt::{Prompt, PromptKind};
use super::super::writing::{Source, Writing, parse_targets};
use super::App;
use crate::editor::Pos;
use crate::key::Key;

/// A numbered list on screen, waiting for a number: `z=`'s suggestions, `:try`'s.
pub struct Choice {
    pub title: &'static str,
    pub lines: Vec<Line<'static>>,
    pub items: Vec<String>,
    pub then: Then,
}

/// What picking an item does.
pub enum Then {
    /// `z=`: the word at (line, start..end) becomes the item, and the miss is logged as
    /// `zw` logs it (only `zg` says "not a mistake").
    Replace {
        line: usize,
        start: usize,
        end: usize,
        typed: String,
    },
    /// `:try`: log my attempt against the item.
    LogTry { typed: String },
    /// `:try` on a trap word: a number logs my attempt against that alternative; any
    /// other key means I meant what I typed, a right try.
    TrapTry { typed: String },
    /// `z=` on the learning list: the word starting at `start` on `line` becomes the
    /// item; `log` when it was misspelt (my slip).
    FixLine {
        line: usize,
        start: usize,
        typed: String,
        log: bool,
    },
    /// Nothing to pick: any key closes it.
    Close,
}

/// `zw`: the word being logged, while I type its right form.
pub struct Correcting {
    line: usize,
    start: usize,
    end: usize,
    typed: String,
}

impl App {
    /// `:draft [15m] [200w]`.
    pub(super) fn draft_command(&mut self, args: &str) {
        let targets = match parse_targets(args) {
            Ok(targets) => targets,
            Err(e) => return self.error(e),
        };
        if !self.close_writing(false) {
            return;
        }
        let mut draft = Writing::draft(targets, Timestamp::now());
        draft.writing_id = self.start_row(writing::Kind::Draft, "", targets);
        self.show_writing(draft);
        self.info("draft · Esc then :w saves it in the ledger · :check checks it · :q closes");
    }

    /// `:e <file>`: a file I wrote elsewhere, checked. A file that doesn't exist yet
    /// starts empty.
    pub(super) fn edit_command(&mut self, args: &str, bang: bool) {
        let name = args.trim();
        if name.is_empty() {
            return self.error("usage: :e <file>".into());
        }
        let path = expand_home(name);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            // A new file: it will end with a newline, as vim writes one.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "\n".to_string(),
            Err(e) => return self.error(format!("can't read {}: {e}", path.display())),
        };
        if !self.close_writing(bang) {
            return;
        }
        self.open_text(Some(path), &text, false);
    }

    /// Opens text in the writing editor and checks it: `:e`, and `spell check` (whose
    /// editor quits the app when it closes).
    pub(super) fn open_text(&mut self, path: Option<PathBuf>, text: &str, close_quits: bool) {
        let mut opened = Writing::text(path, text);
        opened.close_quits = close_quits;
        opened.writing_id = self.start_row(writing::Kind::Check, &opened.saved, Targets::default());
        self.show_writing(opened);
        self.run_pass();
    }

    pub(super) fn show_writing(&mut self, writing: Writing) {
        // The editor comes to the front.
        self.close_overlays();
        // The learning list closes, kept for next time.
        self.close_learning(false);
        self.writing = Some(writing);
    }

    fn start_row(&mut self, kind: writing::Kind, text: &str, targets: Targets) -> Option<i64> {
        let now = Timestamp::now();
        let today = self.calendar().day_of(now);
        match writing::start(self.ledger.conn(), kind, text, targets, now, today) {
            Ok(id) => id,
            Err(e) => {
                self.error(format!("could not write the ledger: {e}"));
                None
            }
        }
    }

    /// `:check`.
    pub(super) fn check_command(&mut self) {
        if self.writing.is_none() {
            return self.error("nothing to check: :draft, or :e <file>".into());
        }
        self.run_pass();
    }

    /// Runs the check pass over the writing editor's text, and says what it found.
    pub(super) fn run_pass(&mut self) {
        let Some(lex) = &self.lexicon else {
            return self
                .error("no dictionary data, so nothing to check against (see spell data)".into());
        };
        let mine = check::personal_words(self.ledger.conn()).unwrap_or_default();
        let Some(writing) = &mut self.writing else {
            return;
        };
        let pass = check::run(&writing.editor.text(), lex, self.options.spelling, &mine);
        let words = pass.words;
        writing.take_pass(pass);
        let flags = writing.flags.len();
        if flags == 0 {
            self.info(&format!("no flags · {words} words"));
        } else {
            let s = if flags == 1 { "" } else { "s" };
            self.info(&format!(
                "{flags} flag{s} · ]s next · z= suggestions · zw log my mistake · zg it's fine"
            ));
        }
    }

    /// `:w [path]`.
    pub(super) fn write_command(&mut self, args: &str, bang: bool) {
        if self.writing.is_none() {
            return self.error("nothing to write: :draft, or :e <file>".into());
        }
        self.save_writing(args.trim(), bang);
    }

    /// Saves the writing editor's text: a draft in the ledger, a file back to its file
    /// (or to `path`, which mustn't be another file that exists, unless `force`: `:w!`).
    /// Returns whether it saved.
    pub(super) fn save_writing(&mut self, path: &str, force: bool) -> bool {
        let Some(writing) = &mut self.writing else {
            return false;
        };
        let text = writing.editor.text();
        let target = match (&writing.source, path) {
            (Source::Draft { .. }, "") => {
                let Some(id) = writing.writing_id else {
                    self.error("this draft has no ledger row to save into".into());
                    return false;
                };
                if let Err(e) = writing::save_draft(self.ledger.conn(), id, &text) {
                    self.error(format!("could not write the ledger: {e}"));
                    return false;
                }
                writing.saved = text;
                let words = prose::words(&writing.saved).len();
                self.info(&format!("draft saved in the ledger · {words} words"));
                return true;
            }
            (Source::Draft { .. }, _) => {
                self.error("a draft is saved in the ledger: :w, with no file name".into());
                return false;
            }
            (Source::Stdin { .. }, "") => {
                self.error("E32: No file name (:w <path>)".into());
                return false;
            }
            (Source::File { path, .. }, "") => path.clone(),
            (_, path) => expand_home(path),
        };
        let endings = match &writing.source {
            Source::File { endings, .. } | Source::Stdin { endings } => *endings,
            Source::Draft { .. } => unreachable!("drafts returned above"),
        };
        let own = matches!(&writing.source, Source::File { path, .. } if *path == target);
        if !own && !force && target.exists() {
            self.error(format!(
                "E13: File exists (add ! to override): {}",
                target.display()
            ));
            return false;
        }
        if let Err(e) = std::fs::write(&target, endings.join(&text)) {
            self.error(format!("can't write {}: {e}", target.display()));
            return false;
        }
        // Writing to another name keeps editing this one, as vim's :w does; stdin
        // becomes the file it was saved as.
        let same = match &writing.source {
            Source::File { path, .. } => *path == target,
            _ => true,
        };
        if same {
            writing.saved = text;
            if let Source::Stdin { endings } = writing.source {
                writing.source = Source::File {
                    path: target.clone(),
                    endings,
                };
            }
        }
        let lines = writing.editor.buffer().line_count();
        self.info(&format!("\"{}\" {lines}L written", target.display()));
        true
    }

    /// `:q`, `:q!`, `:wq`, `:x` with the writing editor on top.
    pub(super) fn quit_writing(&mut self, command: Command, bang: bool) {
        let Some(writing) = &self.writing else {
            return;
        };
        // The test's writing task: `:q` (any of them) ends it and the test, its text
        // kept as a draft's is.
        if let Some(run) = writing.test_run {
            if writing.dirty() && !self.save_writing("", false) {
                return;
            }
            self.measure_writing();
            self.writing = None;
            return self.end_test(run);
        }
        let saved = match command {
            Command::WriteQuit => self.save_writing("", false),
            Command::Exit => !writing.dirty() || self.save_writing("", false),
            _ => true,
        };
        if !saved {
            return;
        }
        let quits = self.writing.as_ref().is_some_and(|w| w.close_quits);
        if self.close_writing(bang) && quits {
            self.flush_time();
            // Closed with :q, so it doesn't come back; what's under it does.
            self.save_place();
            self.end_session();
            self.quit = true;
        }
    }

    /// Closes the writing editor, measuring the session. A file with unsaved changes
    /// stays open (`E37`) unless `force`; a draft is saved in the ledger instead, as
    /// nothing should lose what I wrote. True if it closed (or none was open).
    pub(super) fn close_writing(&mut self, force: bool) -> bool {
        let Some(writing) = &self.writing else {
            return true;
        };
        if writing.test_run.is_some() {
            self.error("the test's writing task is open: :q ends it, and the test".into());
            return false;
        }
        if writing.dirty() && !force {
            if !writing.is_draft() {
                self.error("E37: No write since last change (add ! to override)".into());
                return false;
            }
            if !self.save_writing("", false) {
                return false;
            }
        }
        self.measure_writing();
        self.writing = None;
        true
    }

    /// Writes the session's words and errors into its `writings` row.
    pub(super) fn measure_writing(&mut self) {
        // A draft (or a text that came empty) is measured as it ends: one more pass.
        if self.writing.as_ref().is_some_and(|w| w.measure_at_end) && self.lexicon.is_some() {
            let message = self.message.take();
            self.run_pass();
            self.message = message;
        }
        let Some(writing) = &self.writing else {
            return;
        };
        // A checked text is measured as it came, before I fixed anything; one that
        // came empty (a new file) is measured as it ends, like a draft.
        let words = match writing.first_words {
            Some(words) if !writing.measure_at_end => words,
            _ => prose::words(&writing.editor.text()).len(),
        };
        let (errors, americanisms) = writing.counts();
        let counts = writing::Counts {
            words,
            errors,
            americanisms,
        };
        // The text as I last saved it: checking it again won't measure it again.
        let saved = (!writing.is_draft()).then_some(writing.saved.as_str());
        let measured = match writing.writing_id {
            Some(id) => {
                if let Err(e) =
                    writing::finish(self.ledger.conn(), id, counts, saved, Timestamp::now())
                {
                    return self.error(format!("could not write the ledger: {e}"));
                }
                ""
            }
            None => " · already measured, so not counted again",
        };
        if words > 0 {
            let rate = errors as f64 * 100.0 / words as f64;
            let s = if errors == 1 { "" } else { "s" };
            let american = match americanisms {
                0 => String::new(),
                1 => ", 1 Americanism".into(),
                n => format!(", {n} Americanisms"),
            };
            let summary = format!(
                "{}: {words} words, {errors} error{s} ({rate:.1} per 100 words){american}{measured}",
                writing.name()
            );
            // `spell check` quits as the editor closes: the shell gets the summary.
            if writing.close_quits {
                self.farewell = Some(summary.clone());
            }
            self.info(&summary);
        }
    }

    // The check keys.

    /// `]s`, `[s`.
    pub(super) fn jump_to_flag(&mut self, forward: bool) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        match writing.next_flag(writing.editor.cursor(), forward) {
            Some(pos) => {
                writing.editor.set_cursor(pos);
                self.describe_flag();
            }
            None if writing.flags.is_empty() => self.info("no flags · :check runs the check"),
            None => self.info("no flags left"),
        }
    }

    /// Says what's wrong with the flagged word under the cursor.
    fn describe_flag(&mut self) {
        let Some(writing) = &self.writing else {
            return;
        };
        let Some(flag) = writing.flag_at(writing.editor.cursor()) else {
            return;
        };
        let text = match &flag.kind {
            Kind::NotAWord => format!(
                "{}: not in the British word list · z= suggestions",
                flag.word
            ),
            Kind::American { british } => {
                format!("{}: the American spelling · British: {british}", flag.word)
            }
            Kind::Trap { alternatives } => format!(
                "{}: often confused with {} · zw if it's wrong, zg if it's right",
                flag.word,
                alternatives.join(", ")
            ),
        };
        self.info(&text);
    }

    /// The flagged word under the cursor, or else the prose word there: (line, start,
    /// end, word).
    fn word_here(&self) -> Option<(usize, usize, usize, String)> {
        let writing = self.writing.as_ref()?;
        let pos = writing.editor.cursor();
        if let Some(flag) = writing.flag_at(pos) {
            return Some((flag.line, flag.start, flag.end, flag.word.clone()));
        }
        let line: String = writing.editor.buffer().line(pos.line).iter().collect();
        prose::words(&line)
            .into_iter()
            .find(|w| (w.start..w.end).contains(&pos.col))
            .map(|w| (pos.line, w.start, w.end, w.text))
    }

    /// `z=`: suggestions for the word under the cursor; a number replaces it.
    pub(super) fn suggest_here(&mut self) {
        let Some((line, start, end, word)) = self.word_here() else {
            return self.error("no word under the cursor".into());
        };
        let Some(lex) = &self.lexicon else {
            return self.error("no dictionary data, so no suggestions (see spell data)".into());
        };
        let kind = self
            .writing
            .as_ref()
            .and_then(|w| w.flag_at(Pos::new(line, start)))
            .map(|f| f.kind.clone());
        let mut items: Vec<String> = match kind {
            Some(Kind::American { british }) => vec![british],
            Some(Kind::Trap { alternatives }) => {
                alternatives.iter().map(|a| a.to_string()).collect()
            }
            _ => Vec::new(),
        };
        for s in suggest(lex, &word, self.options.spelling, 9) {
            if !items.contains(&s) {
                items.push(s);
            }
        }
        items.truncate(9);
        if items.is_empty() {
            return self.info(&format!("no suggestions for {word}"));
        }
        let items: Vec<String> = items.iter().map(|s| same_case(&word, s)).collect();
        let lines = self.numbered(&items);
        self.choice = Some(Choice {
            title: " z= · a number puts it in and logs my miss · any other key closes ",
            lines,
            items,
            then: Then::Replace {
                line,
                start,
                end,
                typed: word,
            },
        });
    }

    /// Numbered items with their definitions, for a [`Choice`].
    pub(super) fn numbered(&self, items: &[String]) -> Vec<Line<'static>> {
        items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let definition = self
                    .lexicon
                    .as_ref()
                    .and_then(|l| l.sense(&item.to_lowercase()).or_else(|| l.sense(item)))
                    .map(|s| format!("  {}", s.definition))
                    .unwrap_or_default();
                Line::from(vec![
                    Span::styled(format!("{} ", i + 1), self.theme.key),
                    Span::styled(item.clone(), self.theme.heading),
                    Span::styled(definition, self.theme.dim),
                ])
            })
            .collect()
    }

    /// A key pressed with a [`Choice`] open: a number picks, anything else closes it.
    pub(super) fn pick(&mut self, choice: Choice, key: Key) {
        let picked = key
            .char()
            .and_then(|c| c.to_digit(10))
            .and_then(|n| (n as usize).checked_sub(1))
            .and_then(|i| choice.items.get(i).cloned());
        match (picked, choice.then) {
            (
                Some(item),
                Then::Replace {
                    line,
                    start,
                    end,
                    typed,
                },
            ) => self.log_and_fix(line, start, end, &typed, &item),
            (Some(item), Then::LogTry { typed } | Then::TrapTry { typed }) => {
                self.log_try(&typed, &item)
            }
            (None, Then::TrapTry { typed }) => self.record_right_try(&typed),
            (
                Some(item),
                Then::FixLine {
                    line,
                    start,
                    typed,
                    log,
                },
            ) => self.fix_line(line, start, &typed, &item, log),
            _ => {}
        }
        if self.try_quits {
            self.quit_app();
        }
    }

    /// `zg`: the word under the cursor is fine. Into my dictionary; a trap is passed
    /// for this text only.
    pub(super) fn good_word(&mut self) {
        let Some((line, start, _, word)) = self.word_here() else {
            return self.error("no word under the cursor".into());
        };
        let lower = word.to_lowercase();
        let Some(writing) = &mut self.writing else {
            return;
        };
        let trap = matches!(
            writing.flag_at(Pos::new(line, start)).map(|f| &f.kind),
            Some(Kind::Trap { .. })
        );
        writing.flags.retain(|f| f.word.to_lowercase() != lower);
        if trap {
            writing.dismissed.insert(lower);
            return self.info(&format!("{word}: fine in this text"));
        }
        writing.accepted.insert(lower);
        match check::add_personal_word(self.ledger.conn(), &word, Timestamp::now()) {
            Ok(()) => self.info(&format!("{word}: added to my dictionary")),
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
    }

    /// `zw`: log the word under the cursor as my mistake. I type the right form
    /// (production, not recognition) on the command line.
    pub(super) fn wrong_word(&mut self) {
        let Some((line, start, end, typed)) = self.word_here() else {
            return self.error("no word under the cursor".into());
        };
        self.correcting = Some(Correcting {
            line,
            start,
            end,
            typed,
        });
        self.prompt = Some(Prompt::new(PromptKind::Correction));
        self.message = None;
    }

    /// The right form typed after `zw`: it must be a word. Logged (an Again review)
    /// and put in the text.
    pub(super) fn log_correction(&mut self, text: &str) {
        let Some(c) = self.correcting.take() else {
            return;
        };
        let target = text.trim();
        if target.is_empty() {
            return self.info("not logged");
        }
        let mine = check::personal_words(self.ledger.conn()).unwrap_or_default();
        // Without dictionary data, only a word I already have will do: a mistyped
        // correction would become a card that drills a misspelling.
        let known = match &self.lexicon {
            Some(l) => l.is_word(target, self.options.spelling) || l.is_british_variant(target),
            None => self
                .ledger
                .conn()
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM words WHERE headword = ?1)",
                    [target],
                    |r| r.get(0),
                )
                .unwrap_or(false),
        } || mine.contains(&target.to_lowercase());
        if !known {
            let why = if self.lexicon.is_some() {
                "not in the British word list"
            } else {
                "no dictionary data, and not one of my words"
            };
            return self.error(format!("{why}: {target}"));
        }
        if target == c.typed {
            return self.error(format!("{target} is what's written: nothing to log"));
        }
        self.log_and_fix(c.line, c.start, c.end, &c.typed, target);
    }

    /// `zw` and `z=`: logs my miss (an Again review, due today) and puts the right
    /// word in the text (`u` takes the text back; the log stays).
    fn log_and_fix(&mut self, line: usize, start: usize, end: usize, typed: &str, target: &str) {
        let Some(writing) = &self.writing else {
            return;
        };
        let caught = if writing.is_draft() {
            Caught::Write
        } else {
            Caught::Check
        };
        let slip = Slip {
            target,
            typed,
            caught,
            writing_id: writing.writing_id,
        };
        let logged = match self.log_slip(slip) {
            Ok(logged) => logged,
            Err(e) => return self.error(format!("could not write the ledger: {e}")),
        };
        if let Some(writing) = &mut self.writing {
            writing.replace_word(line, start, end, &same_case(typed, target));
        }
        self.info(&logged_message(typed, &logged));
        self.refresh_counts();
    }

    /// Logs a slip from real writing (`zw`, `:try`).
    pub(super) fn log_slip(&mut self, slip: Slip) -> SqlResult<Logged> {
        let calendar = self.calendar();
        let scheduler = Scheduler::new(self.options.retention);
        let judge = record::Judge {
            now: Timestamp::now(),
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: self.options.spelling,
            lexicon: self.lexicon.as_ref(),
        };
        record::log_slip(self.ledger.conn_mut(), slip, judge)
    }

    /// The statusline's name for the writing editor: `draft [+] · 3m/15m · 87/200w`.
    pub(super) fn writing_status(&self, writing: &Writing) -> String {
        let mut view = writing.name();
        if writing.dirty() {
            view.push_str(" [+]");
        }
        if let Source::Draft { targets, started } = &writing.source {
            let minutes = (Timestamp::now().as_second() - started.as_second()).max(0) / 60;
            if let Some(secs) = targets.secs {
                view.push_str(&format!(" · {minutes}m/{}m", secs / 60));
            }
            if let Some(target) = targets.words {
                let words = prose::words(&writing.editor.text()).len();
                view.push_str(&format!(" · {words}/{target}w"));
            }
        }
        view
    }

    pub(super) fn draw_writing(&mut self, frame: &mut Frame, column: Rect) {
        let show_flags = !self.ed().mode().is_typing();
        let quiet = self.prompt.is_none() && self.popup.is_none() && self.choice.is_none();
        let Some(writing) = &mut self.writing else {
            return;
        };
        let cursor = writing.render(column, frame.buffer_mut(), &self.theme, show_flags);
        if quiet {
            frame.set_cursor_position(cursor);
        }
    }
}

/// What `zw` and `:try` say after logging.
pub(super) fn logged_message(typed: &str, logged: &Logged) -> String {
    let when = if logged.review.is_some() {
        "an Again review, due today"
    } else {
        "due today"
    };
    let new = if logged.new_word {
        " · new to practice"
    } else {
        ""
    };
    format!("logged {typed} → {} · {when}{new}", logged.headword)
}

/// `word` with `like`'s capital first letter: Recieve → Receive.
fn same_case(like: &str, word: &str) -> String {
    let capital = like.chars().next().is_some_and(char::is_uppercase);
    let mut chars = word.chars();
    match chars.next() {
        Some(first) if capital => first.to_uppercase().chain(chars).collect(),
        _ => word.to_string(),
    }
}

/// `~/notes.txt` → the home directory's `notes.txt`.
pub(super) fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}
