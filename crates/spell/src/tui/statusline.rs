//! The statusline: mode, view and position, due and new counts, today's misses and
//! days practised this week, with pending keys on the right (vim's showcmd).
//!
//! ` INSERT │ practice 3/20 │ due 12 · new 5 │ ✗ 2 │ 5/7d                    g `

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use spell_core::status::StatusCounts;

use super::mode::Mode;
use super::theme::Theme;

pub struct Status {
    pub mode: Mode,
    pub view: String,
    /// `3/20`: card in session, or row in a list or help page.
    pub position: Option<(usize, usize)>,
    pub counts: StatusCounts,
    /// Keys typed so far of an unfinished sequence, such as `g` before `gg`.
    pub pending: String,
    /// The plan's day, while a plan runs.
    pub plan_day: Option<u32>,
}

pub fn render(status: &Status, theme: &Theme, area: Rect, buf: &mut Buffer) {
    buf.set_style(area, theme.status);
    let c = status.counts;
    let view = match status.position {
        Some((at, of)) => format!("{} {at}/{of}", status.view),
        None => status.view.to_string(),
    };
    // (separator, text, drop rank). When the line is too narrow, the segment with the
    // highest rank goes first; rank 0 always stays. The mode and pending keys always stay.
    let mut segments = vec![
        ("│ ", view, 0),
        (" │ ", format!("due {}", c.due), 0),
        (" · ", format!("new {}", c.new_left), 1),
        (" │ ", format!("✗ {}", c.misses_today), 2),
        (" │ ", format!("{}/7d", c.days_practised), 3),
    ];
    if let Some(n) = status.plan_day {
        segments.insert(1, (" │ ", format!("plan day {n}"), 2));
    }
    let badge = format!(" {} ", status.mode.label());
    let pending = if status.pending.is_empty() {
        0
    } else {
        width_of(&status.pending) + 2
    };
    let width = |segments: &[(&str, String, u8)]| {
        width_of(&badge)
            + segments
                .iter()
                .map(|(sep, text, _)| width_of(sep) + width_of(text))
                .sum::<usize>()
            + pending
    };
    while width(&segments) > area.width as usize {
        let Some(worst) = segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.2 > 0)
            .max_by_key(|(_, s)| s.2)
            .map(|(i, _)| i)
        else {
            break;
        };
        segments.remove(worst);
    }

    let mut spans = vec![Span::styled(badge, theme.mode(status.mode))];
    for (sep, text, _) in segments {
        spans.push(Span::raw(sep));
        spans.push(Span::raw(text));
    }
    Line::from(spans).render(area, buf);

    if !status.pending.is_empty() {
        let width = (width_of(&status.pending) as u16 + 1).min(area.width);
        let right = Rect {
            x: area.right() - width,
            width,
            ..area
        };
        Line::from(format!("{} ", status.pending)).render(right, buf);
    }
}

fn width_of(text: &str) -> usize {
    Span::raw(text).width()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spell_core::options;

    fn rendered(status: &Status, width: u16) -> String {
        let area = Rect::new(0, 0, width, 1);
        let mut buf = Buffer::empty(area);
        render(
            status,
            &Theme::new(options::Theme::Terminal, false),
            area,
            &mut buf,
        );
        buf.content().iter().map(|c| c.symbol()).collect()
    }

    fn busy() -> Status {
        Status {
            mode: Mode::Command,
            view: "practice".into(),
            position: Some((13, 20)),
            counts: StatusCounts {
                due: 120,
                new_left: 15,
                misses_today: 12,
                days_practised: 5,
            },
            pending: "<leader>".into(),
            plan_day: None,
        }
    }

    #[test]
    fn matches_the_spec_layout() {
        let status = Status {
            mode: Mode::Insert,
            view: "practice".into(),
            position: Some((3, 20)),
            counts: StatusCounts {
                due: 12,
                new_left: 5,
                misses_today: 2,
                days_practised: 5,
            },
            pending: "g".into(),
            plan_day: None,
        };
        let line = rendered(&status, 64);
        let left = " INSERT │ practice 3/20 │ due 12 · new 5 │ ✗ 2 │ 5/7d";
        assert_eq!(line, format!("{left:<62}g "));
    }

    #[test]
    fn narrow_screens_drop_the_week_then_misses_then_new() {
        // The pending keys take the last 9 columns ("<leader> ").
        let full = " COMMAND │ practice 13/20 │ due 120 · new 15 │ ✗ 12 │ 5/7d";
        assert_eq!(rendered(&busy(), 72), format!("{full:<63}<leader> "));
        let no_week = " COMMAND │ practice 13/20 │ due 120 · new 15 │ ✗ 12";
        assert_eq!(rendered(&busy(), 61), format!("{no_week:<52}<leader> "));
        let no_misses = " COMMAND │ practice 13/20 │ due 120 · new 15";
        assert_eq!(rendered(&busy(), 60), format!("{no_misses:<51}<leader> "));
        let least = " COMMAND │ practice 13/20 │ due 120";
        assert_eq!(rendered(&busy(), 46), format!("{least:<37}<leader> "));
    }

    #[test]
    fn the_badge_keeps_its_colours_on_the_reversed_bar() {
        use ratatui::style::{Color, Modifier};
        let area = Rect::new(0, 0, 64, 1);
        let mut buf = Buffer::empty(area);
        let theme = Theme::new(options::Theme::Terminal, false);
        render(&busy(), &theme, area, &mut buf);
        let badge = &buf[(1, 0)];
        assert_eq!(badge.bg, Color::Yellow);
        assert!(!badge.modifier.contains(Modifier::REVERSED));
        assert!(buf[(40, 0)].modifier.contains(Modifier::REVERSED));
    }
}
