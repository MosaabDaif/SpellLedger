//! `:listen` on screen: the box while I type what I hear, then the sentence word by
//! word, with proof marks for each word I got wrong. See `spell_core::dictation`.

use ratatui::text::{Line, Span};
use spell_core::dictation::{Score, Word};

use super::practice::{Lines, View, proof_marks};
use super::theme::Theme;

pub struct ListenView {
    pub sentences: Vec<String>,
    pub at: usize,
    /// Sentences from a file of mine: never cached, and the place isn't kept.
    pub private: bool,
    /// The score, once I've pressed Enter.
    pub result: Option<Score>,
    /// The wrong word under the cursor on the result (`]s`, `[s`, `zw`).
    pub cursor: usize,
    /// This sitting's words and words right.
    pub totals: (usize, usize),
}

impl ListenView {
    pub fn sentence(&self) -> &str {
        &self.sentences[self.at.min(self.sentences.len() - 1)]
    }

    /// The words I got wrong: (typed, word).
    pub fn wrong(&self) -> Vec<(&str, &str)> {
        self.result
            .iter()
            .flat_map(|s| &s.words)
            .filter_map(|w| match w {
                Word::Wrong { typed, word, .. } => Some((typed.as_str(), word.as_str())),
                _ => None,
            })
            .collect()
    }

    pub fn view(&self, theme: &Theme, width: usize, speed: u32) -> View {
        let mut v = Lines::new(theme, width);
        let accuracy = match self.totals {
            (0, _) => String::new(),
            (words, right) => format!(" · {}% right", right * 100 / words),
        };
        v.text(
            &format!(
                "listen · sentence {} of {} · speed {speed}%{accuracy}",
                self.at + 1,
                self.sentences.len()
            ),
            theme.dim,
        );
        v.blank();
        let Some(score) = &self.result else {
            v.text("Type what you hear.", theme.text);
            v.blank();
            v.answer_box();
            v.blank();
            v.text(
                "Enter: check · Esc, then Space replays · - + speed",
                theme.dim,
            );
            return View {
                lines: v.lines,
                box_row: v.box_row,
            };
        };
        // The sentence, each word in the colour of how it went.
        let mut spans = Vec::new();
        for word in &score.words {
            let (text, style) = match word {
                Word::Right(w) => (w.clone(), theme.good),
                Word::Wrong { word, .. } => (word.clone(), theme.miss),
                Word::Missing(w) => (format!("({w})"), theme.dim),
            };
            if !spans.is_empty() {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(text, style));
        }
        v.lines.push(Line::from(spans));
        v.text(
            &format!("{} of {} words right", score.right(), score.total()),
            theme.dim,
        );
        let mut n = 0;
        for word in &score.words {
            if let Word::Wrong { typed, word, ops } = word {
                v.blank();
                let sign = if n == self.cursor { "▸" } else { "✗" };
                v.mark(sign, &format!("{word} (you wrote {typed})"), theme.miss);
                proof_marks(&mut v, ops);
                n += 1;
            }
        }
        let missing: Vec<&str> = score
            .words
            .iter()
            .filter_map(|w| match w {
                Word::Missing(w) => Some(w.as_str()),
                _ => None,
            })
            .collect();
        if !missing.is_empty() {
            v.blank();
            v.text(&format!("left out: {}", missing.join(", ")), theme.dim);
        }
        if !score.extra.is_empty() {
            v.text(&format!("not in it: {}", score.extra.join(", ")), theme.dim);
        }
        v.blank();
        v.text(
            "Enter: next · ]s [s a wrong word · zw logs it as my slip · Space replays",
            theme.dim,
        );
        View {
            lines: v.lines,
            box_row: None,
        }
    }
}
