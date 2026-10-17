//! `:test` on screen: one Recall card per word, then the report. See `spell_core::test`.
//!
//! The card is the same every run: the word's definition and its built-in example with
//! the word gapped, nothing else. No hints, no `K`, no proof marks: after each answer
//! only ✓ or ✗ shows, and the misses come with their proof marks in the report.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use spell_core::cloze;
use spell_core::packs;
use spell_core::practice::Card;
use spell_core::test::{Miss, Run, SIZE, TestWord};

use super::practice::{Lines, View, proof_marks};
use super::theme::Theme;

/// A run in progress: the word on screen and how far it's got.
pub struct TestView {
    pub run: i64,
    pub word: TestWord,
    pub card: Card,
    /// Words answered in this run, before this one.
    pub answered: usize,
    /// Whether the last answer was right: the one line of feedback.
    pub last: Option<bool>,
}

impl TestView {
    pub fn view(&self, theme: &Theme, width: usize) -> View {
        let mut v = Lines::new(theme, width);
        v.text(
            &format!("test · word {} of {SIZE}", self.answered + 1),
            theme.dim,
        );
        match self.last {
            Some(true) => v.mark("✓", "right", theme.good),
            Some(false) => v.mark("✗", "not quite: the misses come at the end", theme.miss),
            None => v.blank(),
        }
        v.blank();
        let letters = cloze::letters(&self.card.headword);
        let pos = self.card.pos.as_deref().unwrap_or("word");
        v.text(&format!("{pos} · {letters} letters"), theme.dim);
        if let Some(definition) = &self.card.definition {
            v.text(definition, theme.text);
        }
        if let Some(gapped) = self
            .card
            .example
            .as_deref()
            .and_then(|e| cloze::cloze(e, &self.card.headword))
        {
            v.blank();
            v.text(&gapped, theme.text);
        }
        v.blank();
        v.answer_box();
        v.blank();
        v.text("Enter: next · no hints during the test", theme.dim);
        View {
            lines: v.lines,
            box_row: v.box_row,
        }
    }
}

/// The report: every finished run side by side, then the last run's misses.
pub struct ReportView {
    pub runs: Vec<Run>,
    /// The misses of the run just finished (or the latest), with their proof marks.
    pub misses: Vec<Miss>,
    /// A line above everything: "Test done", "The 14-day plan is done".
    pub title: String,
    pub scroll: usize,
    /// Lines on screen at the last draw, for Ctrl-d and Ctrl-u.
    pub height: usize,
}

impl ReportView {
    pub fn scroll_by(&mut self, n: isize) {
        self.scroll = self.scroll.saturating_add_signed(n);
    }

    pub fn lines(&self, theme: &Theme, width: usize) -> Vec<Line<'static>> {
        let mut v = Lines::new(theme, width);
        v.text(&self.title, theme.heading);
        v.blank();
        if self.runs.is_empty() {
            v.text("No finished runs yet: :test takes the test.", theme.dim);
            return v.lines;
        }
        // One column per run, newest last; as many as fit beside the labels, which are
        // as wide as the longest pack title (up to half the line).
        const COLUMN: usize = 10;
        let library = packs::library();
        let longest = library
            .packs
            .iter()
            .map(|p| p.title.chars().count() + 3)
            .max();
        let label_width = longest.unwrap_or(22).max(22).min(width / 2);
        let fit = (width.saturating_sub(label_width) / COLUMN).max(1);
        let runs = &self.runs[self.runs.len().saturating_sub(fit)..];
        let row = |label: &str, cells: Vec<String>| {
            let mut text = format!("{label:<label_width$}");
            for cell in cells {
                text.push_str(&format!("{cell:>COLUMN$}"));
            }
            text
        };
        let cells = |f: &dyn Fn(&Run) -> String| runs.iter().map(f).collect::<Vec<_>>();
        v.text(
            &row(
                "",
                cells(&|r| match r.plan_day {
                    Some(n) => format!("day {n}"),
                    None => short_day(&r.day),
                }),
            ),
            theme.heading,
        );
        v.text(&row("taken", cells(&|r| short_day(&r.day))), theme.dim);
        v.text(
            &row("score", cells(&|r| format!("{}/{}", r.right, r.answered))),
            theme.text,
        );
        let mut categories: Vec<&str> = Vec::new();
        for run in runs {
            for (c, _, _) in &run.categories {
                if !categories.contains(&c.as_str()) {
                    categories.push(c);
                }
            }
        }
        for category in categories {
            let name = library
                .pack(category)
                .map(|p| p.title.as_str())
                .unwrap_or(category);
            let label: String = format!("  {name}")
                .chars()
                .take(label_width.saturating_sub(1))
                .collect();
            v.text(
                &row(
                    &label,
                    cells(&|r| {
                        r.categories
                            .iter()
                            .find(|(c, _, _)| c == category)
                            .map(|(_, right, of)| format!("{right}/{of}"))
                            .unwrap_or_else(|| "–".into())
                    }),
                ),
                theme.dim,
            );
        }
        v.text(
            &row(
                "errors per 100 words",
                cells(&|r| r.per_100().map_or("–".into(), |x| format!("{x:.1}"))),
            ),
            theme.text,
        );
        v.text(
            &row("repeat errors", cells(&|r| r.repeat_errors.to_string())),
            theme.text,
        );
        // The first run ever has nothing to compare with.
        let first = self.runs[0].id;
        let since = |r: &Run, n: usize| {
            if r.id == first {
                "–".into()
            } else {
                n.to_string()
            }
        };
        v.text(
            &row("fixed since the last", cells(&|r| since(r, r.fixed.len()))),
            theme.good,
        );
        v.text(
            &row("regressed", cells(&|r| since(r, r.regressed.len()))),
            theme.miss,
        );
        if let Some(last) = self.runs.last() {
            for (label, words) in [("fixed", &last.fixed), ("regressed", &last.regressed)] {
                if !words.is_empty() {
                    v.blank();
                    v.text(&format!("{label}: {}", words.join(", ")), theme.dim);
                }
            }
        }
        v.blank();
        match self.misses.len() {
            0 => v.text("No misses in this run.", theme.good),
            n => {
                let s = if n == 1 { "" } else { "es" };
                v.text(
                    &format!("{n} miss{s}, now in your error log:"),
                    theme.heading,
                );
                for miss in &self.misses {
                    v.blank();
                    v.mark("✗", &miss.headword, theme.miss);
                    proof_marks(&mut v, &miss.ops);
                    for label in &miss.labels {
                        let info = label.info();
                        v.text(&format!("  {}: {}", info.name, info.tip), theme.dim);
                    }
                }
            }
        }
        v.lines
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let height = area.height.saturating_sub(1) as usize;
        self.height = height.max(1);
        let lines = self.lines(theme, area.width as usize);
        self.scroll = self.scroll.min(lines.len().saturating_sub(height));
        let shown: Vec<Line> = lines.into_iter().skip(self.scroll).take(height).collect();
        Paragraph::new(shown).style(theme.text).render(
            Rect {
                height: height as u16,
                ..area
            },
            buf,
        );
        Line::from(Span::styled(
            "j k scroll · q close · :test takes it again",
            theme.dim,
        ))
        .render(
            Rect {
                y: area.y + height as u16,
                height: 1,
                ..area
            },
            buf,
        );
    }
}

/// `2026-10-18` as `18 Oct`.
fn short_day(day: &str) -> String {
    day.parse::<jiff::civil::Date>()
        .map(|d| d.strftime("%-d %b").to_string())
        .unwrap_or_else(|_| day.to_string())
}
