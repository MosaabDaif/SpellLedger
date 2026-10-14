//! `:try <word>` and `spell try <word>`: a deliberate "is this right?" for a word I'm
//! unsure of while writing elsewhere. The argument is my attempt.
//!
//! - ✓: recorded (it counts towards the word being fixed), schedule untouched.
//! - A real word that's a known trap (`loose`): its alternatives, with definitions.
//! - An American spelling: the British form, logged as my mistake at once.
//! - ✗: up to three suggestions with definitions.
//!
//! In the last two lists, a number logs my attempt against that word: an Again review,
//! due today. Any other key closes without logging.

use jiff::Timestamp;
use ratatui::text::{Line, Span};
use spell_core::check;
use spell_core::homophones;
use spell_core::practice::record::{self, Caught, Slip};
use spell_core::scheduler::Scheduler;
use spell_core::suggest::suggest;

use super::App;
use super::writing_view::{Choice, Then, logged_message};

impl App {
    pub(super) fn try_command(&mut self, args: &str) {
        let typed = args.trim();
        if typed.is_empty() {
            return self.error("usage: :try <word>".into());
        }
        let Some(lex) = &self.lexicon else {
            return self
                .error("no dictionary data, so nothing to try against (see spell data)".into());
        };
        let spelling = self.options.spelling;
        let mine = check::personal_words(self.ledger.conn()).unwrap_or_default();
        let known = mine.contains(&typed.to_lowercase())
            || lex.is_word(typed, spelling)
            || lex.is_british_variant(typed);
        let british = (!known)
            .then(|| lex.british_form(typed, spelling))
            .flatten();
        let alternatives = homophones::confused_with(typed);

        if known && alternatives.is_empty() {
            self.record_right_try(typed);
            let mut lines = vec![Line::from(vec![
                Span::styled("✓ ", self.theme.good),
                Span::styled(typed.to_string(), self.theme.heading),
            ])];
            lines.extend(self.numbered(&[typed.to_string()]).into_iter().map(|line| {
                // The definition only: no number to pick.
                Line::from(line.spans.into_iter().skip(2).collect::<Vec<_>>())
            }));
            return self.show_try(lines, Vec::new(), Then::Close, " :try · any key closes ");
        }
        if known {
            let items: Vec<String> = alternatives.iter().map(|a| a.to_string()).collect();
            let mut lines = vec![Line::from(vec![
                Span::styled("✓ ", self.theme.good),
                Span::styled(typed.to_string(), self.theme.heading),
                Span::raw(" is a word, but often confused with:"),
            ])];
            lines.extend(self.numbered(&items));
            return self.show_try(
                lines,
                items,
                Then::TrapTry {
                    typed: typed.to_string(),
                },
                " a number: I meant that one (logs it) · any other key: I meant this ",
            );
        }
        if let Some(british) = british {
            let slip = Slip {
                target: &british,
                typed,
                caught: Caught::Try,
                writing_id: None,
            };
            let note = match self.log_slip(slip) {
                Ok(logged) => logged_message(typed, &logged),
                Err(e) => format!("could not write the ledger: {e}"),
            };
            self.refresh_counts();
            let lines = vec![
                Line::from(vec![
                    Span::styled("✗ ", self.theme.miss),
                    Span::styled(typed.to_string(), self.theme.heading),
                    Span::raw(" is the American spelling"),
                ]),
                Line::from(vec![
                    Span::raw("British: "),
                    Span::styled(british, self.theme.heading),
                ]),
                Line::from(Span::styled(note, self.theme.dim)),
            ];
            return self.show_try(lines, Vec::new(), Then::Close, " :try · any key closes ");
        }
        let items = suggest(lex, typed, spelling, 3);
        let mut lines = vec![Line::from(vec![
            Span::styled("✗ ", self.theme.miss),
            Span::styled(typed.to_string(), self.theme.heading),
            Span::raw(" is not in the British word list"),
        ])];
        if items.is_empty() {
            lines.push(Line::from("no suggestions"));
            return self.show_try(lines, Vec::new(), Then::Close, " :try · any key closes ");
        }
        lines.extend(self.numbered(&items));
        self.show_try(
            lines,
            items,
            Then::LogTry {
                typed: typed.to_string(),
            },
            " a number: that's the word (logs my attempt) · any other key closes ",
        );
    }

    fn show_try(
        &mut self,
        lines: Vec<Line<'static>>,
        items: Vec<String>,
        then: Then,
        title: &'static str,
    ) {
        // What `spell try` prints when the app closes: the verdict (a logged pick
        // replaces it). `:try` inside the app keeps it to the screen.
        let plain =
            |line: &Line| -> String { line.spans.iter().map(|s| s.content.as_ref()).collect() };
        self.farewell = self.try_quits.then(|| match &then {
            Then::Close => lines.iter().map(plain).collect::<Vec<_>>().join(" · "),
            _ => lines.first().map(plain).unwrap_or_default(),
        });
        self.choice = Some(Choice {
            title,
            lines,
            items,
            then,
        });
    }

    pub(super) fn record_right_try(&mut self, word: &str) {
        let calendar = self.calendar();
        let scheduler = Scheduler::new(self.options.retention);
        let judge = record::Judge {
            now: Timestamp::now(),
            calendar: &calendar,
            scheduler: &scheduler,
            spelling: self.options.spelling,
            lexicon: self.lexicon.as_ref(),
        };
        if let Err(e) = record::log_correct_try(self.ledger.conn(), word, judge) {
            self.error(format!("could not write the ledger: {e}"));
        }
    }

    /// A number picked in `:try`'s list: my attempt, logged against that word.
    pub(super) fn log_try(&mut self, typed: &str, target: &str) {
        let slip = Slip {
            target,
            typed,
            caught: Caught::Try,
            writing_id: None,
        };
        match self.log_slip(slip) {
            Ok(logged) => {
                let note = logged_message(typed, &logged);
                if self.try_quits {
                    self.farewell = Some(note.clone());
                }
                self.info(&note);
            }
            Err(e) => self.error(format!("could not write the ledger: {e}")),
        }
        self.refresh_counts();
    }
}
