//! The progress view: `:today` in the app, and `spell today` in a pane of its own.
//!
//! ```text
//! today · Wed 14 Oct                                     Tab week · q close
//! ╭ today ─────────────────────────╮╭ words 4 ─────────────────────────────╮
//! │ reviews  ■■■■■■■■■■□□□  14/18  ││ ✗ separate   seperate  unstressed …  │
//! │ new      ■■■■□□□□□□□□□   4/10  ││ ✓ outline                            │
//! │ right    ■■■■■■■■■■■□□    86%  │╰──────────────────────────────────────╯
//! │ misses   ■■□□□□□□□□□□□      2  │╭ slips ───────────────────────────────╮
//! ╰────────────────────────────────╯│ unstressed vowel  ⣿⣿⣿⣿⣿⣿          3  │
//! ╭ week ──────────────────────────╮╰──────────────────────────────────────╯
//! ```
//!
//! Wide screens get two columns; a narrow pane stacks the boxes. Red is only for
//! misspellings (misses, ✗, the slips bars). Meters towards a target are green, and
//! every one has its number beside it, so nothing relies on colour.

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Widget};
use spell_core::progress::{Progress, Span as Range, WordLine};

use super::theme::Theme;

/// What the view shows besides the data: which span, and how far the words list has
/// scrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressView {
    pub span: Range,
    pub scroll: usize,
}

impl ProgressView {
    pub fn new(span: Range) -> ProgressView {
        ProgressView { span, scroll: 0 }
    }

    /// Tab: the other span, from the top.
    pub fn switch(&mut self) {
        self.span = self.span.next();
        self.scroll = 0;
    }

    pub fn scroll_by(&mut self, n: isize, words: usize) {
        self.scroll = self
            .scroll
            .saturating_add_signed(n)
            .min(words.saturating_sub(1));
    }
}

/// Wider than this gets two columns.
const TWO_COLUMNS: u16 = 70;

/// Draws the whole view in `area`. `keys` is the hint at the top right.
pub fn render(
    view: &ProgressView,
    p: &Progress,
    keys: &str,
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
) {
    let [header, body] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    header_line(p, keys, header.width as usize, theme).render(header, buf);
    let slips_height = (p.slips.len() as u16).clamp(1, 6) + 2;
    if area.width >= TWO_COLUMNS {
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)])
                .areas(body);
        let [numbers, week, _] = Layout::vertical([
            Constraint::Length(6),
            Constraint::Length(8),
            Constraint::Fill(1),
        ])
        .areas(left);
        let [words, slips] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(slips_height)]).areas(right);
        numbers_box(p, numbers, buf, theme);
        week_box(p, week, buf, theme);
        words_box(view, p, words, buf, theme);
        slips_box(p, slips, buf, theme);
    } else {
        // A short pane drops whole boxes rather than squashing them all: the week
        // goes first, then the slips. Practice and at least a few words always stay.
        const WORDS: u16 = 5;
        let with_slips = body.height >= 6 + slips_height + WORDS;
        let with_week = with_slips && body.height >= 6 + slips_height + 8 + WORDS;
        let mut heights = vec![Constraint::Length(6)];
        if with_slips {
            heights.push(Constraint::Length(slips_height));
        }
        if with_week {
            heights.push(Constraint::Length(8));
        }
        heights.push(Constraint::Fill(1));
        let areas = Layout::vertical(heights).split(body);
        numbers_box(p, areas[0], buf, theme);
        if with_slips {
            slips_box(p, areas[1], buf, theme);
        }
        if with_week {
            week_box(p, areas[2], buf, theme);
        }
        words_box(view, p, areas[areas.len() - 1], buf, theme);
    }
}

/// `today · Wed 14 Oct` or `this week · 8 Oct–14 Oct`, and the keys on the right when
/// they fit.
fn header_line<'a>(p: &Progress, keys: &'a str, width: usize, theme: &Theme) -> Line<'a> {
    let when = match p.span {
        Range::Day => p.to.strftime("%a %-d %b").to_string(),
        Range::Week => format!("{}–{}", p.from.strftime("%-d %b"), p.to.strftime("%-d %b")),
    };
    let title = format!(" {} · {when}", p.span.name());
    let fits = |k: &str| width > title.chars().count() + k.chars().count() + 1;
    let keys = if fits(keys) { keys } else { "Tab · q" };
    let gap = width.saturating_sub(title.chars().count() + keys.chars().count() + 1);
    let mut spans = vec![Span::styled(title, theme.heading)];
    if gap > 0 {
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled(keys, theme.dim));
    }
    Line::from(spans)
}

fn boxed<'a>(title: String, theme: &Theme) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.dim)
        .title(Span::styled(format!(" {title} "), theme.heading))
}

fn numbers_box(p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = boxed("practice".to_string(), theme);
    let inner = block.inner(area);
    block.render(area, buf);
    let width = inner.width as usize;
    let due = p.reviews + p.due_left;
    let percent = |a: u32, b: u32| {
        if b == 0 {
            0.0
        } else {
            f64::from(a) / f64::from(b)
        }
    };
    let lines = vec![
        meter_line(
            "reviews",
            percent(p.reviews, due),
            &format!("{}/{due}", p.reviews),
            theme.meter,
            width,
            theme,
        ),
        meter_line(
            "new",
            percent(p.new_started, p.new_limit),
            &format!("{}/{}", p.new_started, p.new_limit),
            theme.meter,
            width,
            theme,
        ),
        meter_line(
            "right",
            percent(p.right, p.graded),
            &if p.graded == 0 {
                "—".to_string()
            } else {
                format!("{:.0}%", 100.0 * percent(p.right, p.graded))
            },
            theme.meter,
            width,
            theme,
        ),
        meter_line(
            "misses",
            percent(p.misses(), p.graded),
            &p.misses().to_string(),
            theme.miss,
            width,
            theme,
        ),
    ];
    Paragraph::new(lines).render(inner, buf);
}

/// `reviews  ■■■■■■□□□□  14/18`: a name, a meter filling the room, a value.
fn meter_line(
    name: &str,
    fill: f64,
    value: &str,
    on: Style,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let cells = width.saturating_sub(9 + 7).max(4);
    let filled = ((fill.clamp(0.0, 1.0) * cells as f64).round() as usize).min(cells);
    Line::from(vec![
        Span::raw(format!(" {name:<8}")),
        Span::styled("■".repeat(filled), on),
        Span::styled("□".repeat(cells - filled), theme.dim),
        Span::raw(format!("{value:>6} ")),
    ])
}

/// The last 7 days (reviews, right %) and the next 7 (cards due).
fn week_box(p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = boxed("week".to_string(), theme);
    let inner = block.inner(area);
    block.render(area, buf);
    let initials = |days: &mut dyn Iterator<Item = jiff::civil::Date>| -> String {
        days.map(|d| d.strftime("%a").to_string().chars().next().unwrap_or(' '))
            .map(|c| format!("{c} "))
            .collect()
    };
    let reviews: Vec<u32> = p.week.iter().map(|d| d.reviews).collect();
    let right: Vec<Option<f64>> = p
        .week
        .iter()
        .map(|d| (d.graded > 0).then(|| f64::from(d.right) / f64::from(d.graded)))
        .collect();
    let ahead: Vec<u32> = p.ahead.iter().map(|(_, n)| *n).collect();
    let (graded, right_total) = p
        .week
        .iter()
        .fold((0, 0), |(g, r), d| (g + d.graded, r + d.right));
    let right_avg = if graded == 0 {
        "—".to_string()
    } else {
        format!("{:.0}%", 100.0 * f64::from(right_total) / f64::from(graded))
    };
    let label = |s: &str| Span::raw(format!(" {s:<9}"));
    let lines = vec![
        Line::from(vec![
            label(""),
            Span::styled(initials(&mut p.week.iter().map(|d| d.day)), theme.dim),
        ]),
        Line::from(vec![
            label("reviews"),
            Span::styled(bars(&scaled(&reviews)), theme.meter),
            Span::raw(format!("{:>6}", reviews.iter().sum::<u32>())),
        ]),
        Line::from(vec![
            label("right"),
            Span::styled(bars(&right), theme.meter),
            Span::raw(format!("{right_avg:>6}")),
        ]),
        Line::default(),
        Line::from(vec![
            label("due"),
            Span::styled(initials(&mut p.ahead.iter().map(|(d, _)| *d)), theme.dim),
        ]),
        Line::from(vec![
            label(""),
            Span::styled(bars(&scaled(&ahead)), theme.text),
            Span::raw(format!("{:>6}", ahead.iter().sum::<u32>())),
        ]),
    ];
    Paragraph::new(lines).render(inner, buf);
}

/// Counts as fractions of the largest.
fn scaled(counts: &[u32]) -> Vec<Option<f64>> {
    let max = counts.iter().copied().max().unwrap_or(0);
    counts
        .iter()
        .map(|&n| (n > 0).then(|| f64::from(n) / f64::from(max)))
        .collect()
}

/// `▂ ▅ ▇ · █`: one bar per value, `·` for none.
fn bars(values: &[Option<f64>]) -> String {
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    values
        .iter()
        .map(|v| match v {
            None => '·',
            Some(f) => LEVELS[((f.clamp(0.0, 1.0) * 7.0).round() as usize).min(7)],
        })
        .map(|c| format!("{c} "))
        .collect()
}

/// Every word answered in the span: ✗ with what I typed and why, or ✓.
fn words_box(view: &ProgressView, p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = boxed(format!("words {}", p.words.len()), theme);
    let inner = block.inner(area);
    block.render(area, buf);
    if p.words.is_empty() {
        Paragraph::new(Line::styled(" nothing answered yet", theme.dim)).render(inner, buf);
        return;
    }
    // Columns as wide as their longest entry, so nothing is cut while there's room.
    let typed_of = |w: &WordLine| w.typed.clone().unwrap_or_else(|| "(hints)".to_string());
    let word_w = p
        .words
        .iter()
        .map(|w| w.headword.chars().count())
        .max()
        .unwrap_or(0);
    let typed_w = p
        .words
        .iter()
        .filter(|w| w.misses > 0)
        .map(|w| typed_of(w).chars().count())
        .max()
        .unwrap_or(0);
    let width = inner.width as usize;
    let lines: Vec<Line> = p
        .words
        .iter()
        .skip(view.scroll)
        .take(inner.height as usize)
        .map(|w| {
            if w.misses == 0 {
                return Line::from(vec![
                    Span::styled(" ✓ ", theme.meter),
                    Span::raw(w.headword.clone()),
                ]);
            }
            let why = w.label.map_or("", |l| l.info().name);
            let used = 3 + word_w + 2 + typed_w + 2;
            Line::from(vec![
                Span::styled(" ✗ ", theme.miss),
                Span::raw(format!("{:<word_w$}  ", w.headword)),
                Span::styled(format!("{:<typed_w$}  ", typed_of(w)), theme.miss),
                Span::styled(fit(why, width.saturating_sub(used)), theme.dim),
            ])
        })
        .collect();
    Paragraph::new(lines).render(inner, buf);
}

/// The span's labels as bars.
fn slips_box(p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = boxed("slips".to_string(), theme);
    let inner = block.inner(area);
    block.render(area, buf);
    if p.slips.is_empty() {
        Paragraph::new(Line::styled(" no slips", theme.dim)).render(inner, buf);
        return;
    }
    let max = p.slips.iter().map(|(_, n)| *n).max().unwrap_or(1);
    let width = inner.width as usize;
    // Names as wide as the longest, but leaving at least 8 cells for the bars.
    let longest = p
        .slips
        .iter()
        .map(|(l, _)| l.info().name.chars().count())
        .max()
        .unwrap_or(0);
    let name_w = longest.min(width.saturating_sub(1 + 8 + 5));
    let room = width.saturating_sub(1 + name_w + 1 + 5).max(2);
    let lines: Vec<Line> = p
        .slips
        .iter()
        .take(inner.height as usize)
        .map(|(label, n)| {
            let len =
                (((f64::from(*n) / f64::from(max)) * room as f64).ceil() as usize).clamp(1, room);
            Line::from(vec![
                Span::raw(format!(" {:<name_w$} ", fit(label.info().name, name_w))),
                Span::styled("⣿".repeat(len), theme.miss),
                Span::raw(" ".repeat(room - len)),
                Span::raw(format!("{n:>4} ")),
            ])
        })
        .collect();
    Paragraph::new(lines).render(inner, buf);
}

/// Cuts `text` to `width` characters, ending in `…` when cut.
fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(width.saturating_sub(1)).collect();
    if width > 0 {
        cut.push('…');
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_scale_to_the_largest() {
        assert_eq!(bars(&scaled(&[0, 2, 4])), "· ▅ █ ");
    }

    #[test]
    fn meters_fill_by_fraction_and_never_overflow() {
        let theme = Theme::new(spell_core::options::Theme::Terminal, true);
        let line = meter_line("new", 0.5, "5/10", theme.meter, 26, &theme);
        assert_eq!(line.to_string(), " new     ■■■■■□□□□□  5/10 ");
        let full = meter_line("new", 2.0, "20/10", theme.meter, 26, &theme);
        assert!(!full.to_string().contains('□'));
    }

    #[test]
    fn scrolling_stays_in_the_list() {
        let mut view = ProgressView::new(Range::Day);
        view.scroll_by(5, 3);
        assert_eq!(view.scroll, 2);
        view.scroll_by(-9, 3);
        assert_eq!(view.scroll, 0);
        view.switch();
        assert_eq!(view.span, Range::Week);
    }
}

#[cfg(test)]
mod snapshots {
    use super::*;
    use jiff::civil::date;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use spell_core::labels::Label;
    use spell_core::progress::{DayLine, WordLine};

    /// A day with some of everything, on fixed dates.
    fn sample(span: Range) -> Progress {
        let to = date(2026, 10, 14);
        let from = match span {
            Range::Day => to,
            Range::Week => date(2026, 10, 8),
        };
        let word = |headword: &str, misses, typed: Option<&str>, label| WordLine {
            headword: headword.into(),
            misses,
            typed: typed.map(str::to_string),
            label,
        };
        Progress {
            span,
            from,
            to,
            reviews: 14,
            due_left: 4,
            new_started: 4,
            new_limit: 10,
            graded: 14,
            right: 12,
            words: vec![
                word(
                    "separate",
                    1,
                    Some("seperate"),
                    Some(Label::UnstressedVowel),
                ),
                word("receive", 1, Some("recieve"), Some(Label::IeEi)),
                word("outline", 0, None, None),
                word("colour", 0, None, None),
            ],
            slips: vec![
                (Label::UnstressedVowel, 3),
                (Label::IeEi, 2),
                (Label::MissingDouble, 1),
            ],
            week: (0..7)
                .map(|n| DayLine {
                    day: date(2026, 10, 8 + n),
                    reviews: [0, 12, 18, 9, 20, 15, 14][n as usize],
                    graded: [0, 12, 18, 9, 20, 15, 14][n as usize],
                    right: [0, 10, 17, 8, 20, 13, 12][n as usize],
                })
                .collect(),
            ahead: (0..7)
                .map(|n| (date(2026, 10, 14 + n), [4, 11, 7, 0, 9, 3, 5][n as usize]))
                .collect(),
        }
    }

    fn draw(span: Range, width: u16, height: u16) -> String {
        let theme = Theme::new(spell_core::options::Theme::Terminal, true);
        let p = sample(span);
        let view = ProgressView::new(span);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|f| {
                render(
                    &view,
                    &p,
                    "Tab day/week · q quit",
                    f.area(),
                    f.buffer_mut(),
                    &theme,
                )
            })
            .unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn snapshot_day_wide() {
        insta::assert_snapshot!(draw(Range::Day, 80, 24));
    }

    #[test]
    fn snapshot_week_wide() {
        insta::assert_snapshot!(draw(Range::Week, 80, 24));
    }

    /// A short pane still shows some words (the boxes above give way).
    #[test]
    fn snapshot_day_short_pane() {
        insta::assert_snapshot!(draw(Range::Day, 40, 14));
    }

    #[test]
    fn snapshot_day_narrow_pane() {
        insta::assert_snapshot!(draw(Range::Day, 40, 32));
    }
}

#[cfg(test)]
mod colours {
    use super::*;
    use ratatui::style::Color;
    use spell_core::progress::{DayLine, WordLine};

    /// A day with nothing done yet, and one miss to show where red belongs.
    fn quiet_day() -> Progress {
        let to = jiff::civil::date(2026, 10, 14);
        Progress {
            span: Range::Day,
            from: to,
            to,
            reviews: 0,
            due_left: 12,
            new_started: 0,
            new_limit: 10,
            graded: 1,
            right: 0,
            words: vec![WordLine {
                headword: "separate".into(),
                misses: 1,
                typed: Some("seperate".into()),
                label: None,
            }],
            slips: Vec::new(),
            week: (0..7)
                .map(|n| DayLine {
                    day: to,
                    reviews: n,
                    graded: n,
                    right: n,
                })
                .collect(),
            ahead: vec![(to, 12); 7],
        }
    }

    /// The foreground colours used on a row of the numbers box (the left 35 columns;
    /// the words box beside it has its own red).
    fn row_colours(buf: &Buffer, y: u16) -> Vec<Color> {
        (0..35)
            .filter_map(|x| {
                buf.cell((x, y))
                    .and_then(|c| (c.symbol() != " ").then_some(c.fg))
            })
            .collect()
    }

    #[test]
    fn red_is_only_for_misspellings() {
        let theme = Theme::new(spell_core::options::Theme::Terminal, false);
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        render(
            &ProgressView::new(Range::Day),
            &quiet_day(),
            "",
            area,
            &mut buf,
            &theme,
        );
        // Rows 2-5: reviews, new, right, misses (row 0 is the header, row 1 a border).
        for (y, name) in [(2, "reviews"), (3, "new"), (4, "right")] {
            assert!(
                !row_colours(&buf, y).contains(&Color::Red),
                "{name}: nothing done yet is not a mistake"
            );
        }
        assert!(row_colours(&buf, 5).contains(&Color::Red), "misses are red");
    }
}
