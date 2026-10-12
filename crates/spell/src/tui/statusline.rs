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
    pub view: &'static str,
    /// `3/20`: card in session, or row in a list or help page.
    pub position: Option<(usize, usize)>,
    pub counts: StatusCounts,
    /// Keys typed so far of an unfinished sequence, such as `g` before `gg`.
    pub pending: String,
}

pub fn render(status: &Status, theme: &Theme, area: Rect, buf: &mut Buffer) {
    buf.set_style(area, theme.status);
    let view = match status.position {
        Some((at, of)) => format!("{} {at}/{of}", status.view),
        None => status.view.to_string(),
    };
    let c = status.counts;
    let left = Line::from(vec![
        Span::styled(
            format!(" {} ", status.mode.label()),
            theme.mode(status.mode),
        ),
        Span::raw(format!(
            "│ {view} │ due {} · new {} │ ✗ {} │ {}/7d",
            c.due, c.new_left, c.misses_today, c.days_practised
        )),
    ]);
    left.render(area, buf);

    if !status.pending.is_empty() {
        let width = (status.pending.chars().count() as u16 + 1).min(area.width);
        let right = Rect {
            x: area.right() - width,
            width,
            ..area
        };
        Line::from(format!("{} ", status.pending)).render(right, buf);
    }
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

    #[test]
    fn matches_the_spec_layout() {
        let status = Status {
            mode: Mode::Insert,
            view: "practice",
            position: Some((3, 20)),
            counts: StatusCounts {
                due: 12,
                new_left: 5,
                misses_today: 2,
                days_practised: 5,
            },
            pending: "g".into(),
        };
        let line = rendered(&status, 64);
        let left = " INSERT │ practice 3/20 │ due 12 · new 5 │ ✗ 2 │ 5/7d";
        assert_eq!(line, format!("{left:<62}g "));
    }
}
