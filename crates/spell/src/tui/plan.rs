//! `:plan`: today's five blocks, how long I've spent in each, and Enter to start one.
//! The pattern block shows its rule card first. See `spell_core::plan`.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use spell_core::plan::{Block, DAYS, Pattern};
use spell_core::practice::Selection;

use super::practice::Lines;
use super::theme::Theme;

pub struct PlanView {
    /// Today's plan day.
    pub n: u32,
    pub pattern: Pattern,
    /// What the pattern block drills, in words: `-ise and -yse`, `the test`.
    pub pattern_name: String,
    /// Seconds in each block today, in [`Block::ALL`]'s order.
    pub seconds: [u32; 5],
    /// Speech works, so the listening block is `:listen`; else it's skipped.
    pub listening: bool,
    /// The block under the cursor.
    pub cursor: usize,
    /// Enter on the pattern block: its rule card, before drilling.
    pub rule: Option<RuleCard>,
}

/// A Study-style card with the day's rule and two of its words; Enter drills them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleCard {
    pub title: String,
    pub rule: String,
    /// (word, its example sentence).
    pub examples: Vec<(String, String)>,
    pub then: Selection,
}

impl PlanView {
    pub fn block(&self) -> Block {
        Block::ALL[self.cursor.min(Block::ALL.len() - 1)]
    }

    pub fn move_by(&mut self, n: isize) {
        self.cursor = self
            .cursor
            .saturating_add_signed(n)
            .min(Block::ALL.len() - 1);
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let width = area.width as usize;
        let mut v = Lines::new(theme, width);
        let footer;
        if let Some(card) = &self.rule {
            v.text(&format!("pattern of the day · day {}", self.n), theme.dim);
            v.blank();
            v.text(&card.title, theme.heading);
            v.text(&card.rule, theme.text);
            for (word, example) in &card.examples {
                v.blank();
                v.text(word, theme.heading);
                v.text(example, theme.dim);
            }
            footer = "Enter: drill it now · q back to the plan";
        } else {
            v.text(
                &format!("The 14-day plan · day {} of {DAYS}", self.n),
                theme.heading,
            );
            v.blank();
            for (i, block) in Block::ALL.into_iter().enumerate() {
                let (low, high) = block.minutes();
                let minutes = self.seconds[i] / 60;
                let (sign, what) = match block {
                    Block::Listening if !self.listening => {
                        ("–", "skipped: no text-to-speech".to_string())
                    }
                    _ => {
                        let sign = if minutes >= low {
                            "●"
                        } else if minutes > 0 {
                            "◐"
                        } else {
                            "○"
                        };
                        let range = if low == high {
                            format!("{low}")
                        } else {
                            format!("{low}–{high}")
                        };
                        (sign, format!("{minutes} of {range} min"))
                    }
                };
                let name = match block {
                    Block::Pattern => format!("{}: {}", block.name(), self.pattern_name),
                    _ => block.name().to_string(),
                };
                let style = if i == self.cursor {
                    theme.selection
                } else {
                    theme.text
                };
                v.lines.push(Line::from(vec![
                    Span::styled(format!("{sign} "), style),
                    Span::styled(format!("{name:<40}"), style),
                    Span::styled(what, if i == self.cursor { style } else { theme.dim }),
                ]));
            }
            footer = "j k move · Enter start · q close";
        }
        let height = area.height.saturating_sub(1);
        Paragraph::new(v.lines)
            .style(theme.text)
            .render(Rect { height, ..area }, buf);
        Line::from(Span::styled(footer, theme.dim)).render(
            Rect {
                y: area.y + height,
                height: 1,
                ..area
            },
            buf,
        );
    }
}
