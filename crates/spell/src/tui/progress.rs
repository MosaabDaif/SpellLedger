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

/// The panels `j` and `k` move in (`h` and `l` go between them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Panel {
    Words,
    Slips,
    Offenders,
}

/// What the view shows besides the data: which span, which panel has the cursor, and
/// where it is in each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgressView {
    pub span: Range,
    pub panel: Panel,
    /// The first word shown.
    pub scroll: usize,
    /// The label under the cursor in the slips panel.
    pub slip: usize,
    /// The word under the cursor among the repeat offenders.
    pub offender: usize,
    /// Enter drills a slip: in the app, not in `spell today` (read-only).
    pub drills: bool,
}

impl ProgressView {
    pub fn new(span: Range) -> ProgressView {
        ProgressView {
            span,
            panel: Panel::Words,
            scroll: 0,
            slip: 0,
            offender: 0,
            drills: true,
        }
    }

    /// `:slips`: the last 30 days, the cursor on the slips.
    pub fn slips() -> ProgressView {
        ProgressView {
            panel: Panel::Slips,
            ..ProgressView::new(Range::Month)
        }
    }

    /// Tab: the next span, every cursor back at the top.
    pub fn switch(&mut self) {
        self.span = self.span.next();
        self.scroll = 0;
        self.slip = 0;
        self.offender = 0;
    }

    /// `l` (and `h`, backwards): the next panel.
    pub fn next_panel(&mut self, forward: bool) {
        let order = [Panel::Words, Panel::Slips, Panel::Offenders];
        let at = order.iter().position(|&p| p == self.panel).unwrap_or(0);
        let n = order.len();
        self.panel = order[if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        }];
    }

    /// `j`, `k`: down or up in the focused panel, staying inside it.
    pub fn move_by(&mut self, n: isize, p: &Progress) {
        let (at, len) = match self.panel {
            Panel::Words => (&mut self.scroll, p.words.len()),
            Panel::Slips => (&mut self.slip, p.slips.len()),
            Panel::Offenders => (&mut self.offender, p.offenders.len()),
        };
        *at = at.saturating_add_signed(n).min(len.saturating_sub(1));
    }

    /// After the data is read again: the cursors stay inside the lists.
    pub fn keep_inside(&mut self, p: &Progress) {
        self.scroll = self.scroll.min(p.words.len().saturating_sub(1));
        self.slip = self.slip.min(p.slips.len().saturating_sub(1));
        self.offender = self.offender.min(p.offenders.len().saturating_sub(1));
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
    // The slips: up to 6 labels, then the one under the cursor's tip and pack.
    let slips_height =
        (p.slips.len() as u16).clamp(1, 6) + 2 + if p.slips.is_empty() { 0 } else { 2 };
    let offenders_height = (p.offenders.len() as u16).clamp(1, 5) + 2;
    if area.width >= TWO_COLUMNS {
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)])
                .areas(body);
        let [numbers, week, trend, offenders] = Layout::vertical([
            Constraint::Length(NUMBERS),
            Constraint::Length(8),
            Constraint::Length(5),
            Constraint::Fill(1),
        ])
        .areas(left);
        let [words, slips] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(slips_height)]).areas(right);
        numbers_box(p, numbers, buf, theme);
        week_box(p, week, buf, theme);
        trend_box(p, trend, buf, theme);
        offenders_box(view, p, offenders, buf, theme);
        words_box(view, p, words, buf, theme);
        slips_box(view, p, slips, buf, theme);
    } else {
        // A short pane drops whole boxes rather than squashing them all, keeping the
        // practice numbers and some words: the slips stay longest, the week goes first.
        const WORDS: u16 = 5;
        let mut room = body.height.saturating_sub(NUMBERS + WORDS);
        let mut fits = |height: u16| {
            let ok = height <= room;
            if ok {
                room -= height;
            }
            ok
        };
        let with_slips = fits(slips_height);
        let with_trend = fits(5);
        let with_offenders = fits(offenders_height);
        let with_week = fits(8);
        let mut heights = vec![Constraint::Length(NUMBERS)];
        for (on, height) in [
            (with_slips, slips_height),
            (with_trend, 5),
            (with_offenders, offenders_height),
            (with_week, 8),
        ] {
            if on {
                heights.push(Constraint::Length(height));
            }
        }
        heights.push(Constraint::Fill(1));
        let areas = Layout::vertical(heights).split(body);
        let mut next = 0;
        let mut area = || {
            next += 1;
            areas[next]
        };
        numbers_box(p, areas[0], buf, theme);
        if with_slips {
            slips_box(view, p, area(), buf, theme);
        }
        if with_trend {
            trend_box(p, area(), buf, theme);
        }
        if with_offenders {
            offenders_box(view, p, area(), buf, theme);
        }
        if with_week {
            week_box(p, area(), buf, theme);
        }
        words_box(view, p, areas[areas.len() - 1], buf, theme);
    }
}

/// `today · Wed 14 Oct`, `this week · 8 Oct–14 Oct`, `all time · since 1 Sep 2026`, and
/// the keys on the right when they fit.
fn header_line<'a>(p: &Progress, keys: &'a str, width: usize, theme: &Theme) -> Line<'a> {
    let when = match p.span {
        Range::Day => p.to.strftime("%a %-d %b").to_string(),
        Range::Week | Range::Month => {
            format!("{}–{}", p.from.strftime("%-d %b"), p.to.strftime("%-d %b"))
        }
        Range::All => format!("since {}", p.from.strftime("%-d %b %Y")),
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

/// A box the cursor is in: its border stands out, so `j` and `k` say where they act.
fn focused<'a>(title: String, on: bool, theme: &Theme) -> Block<'a> {
    let block = boxed(title, theme);
    if on {
        block.border_style(theme.heading)
    } else {
        block
    }
}

/// The practice box's height: five lines and the border.
const NUMBERS: u16 = 7;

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
        // `:listen`: words I wrote down right, of the words dictated.
        meter_line(
            "listen",
            percent(p.dictation.1, p.dictation.0),
            &if p.dictation.0 == 0 {
                "—".to_string()
            } else {
                format!("{:.0}%", 100.0 * percent(p.dictation.1, p.dictation.0))
            },
            theme.meter,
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
    let block = focused(
        format!("words {}", p.words.len()),
        view.panel == Panel::Words,
        theme,
    );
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

/// The span's labels as bars; the one under the cursor with its fix tip and pack.
fn slips_box(view: &ProgressView, p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let on = view.panel == Panel::Slips;
    let block = focused("slips".to_string(), on, theme);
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
    let rows = (inner.height as usize).saturating_sub(2).max(1);
    let skip = view.slip.saturating_sub(rows - 1);
    let mut lines: Vec<Line> = p
        .slips
        .iter()
        .enumerate()
        .skip(skip)
        .take(rows)
        .map(|(i, (label, n))| {
            let len =
                (((f64::from(*n) / f64::from(max)) * room as f64).ceil() as usize).clamp(1, room);
            let name_style = if on && i == view.slip {
                theme.selection
            } else {
                theme.text
            };
            Line::from(vec![
                Span::raw(" "),
                Span::styled(
                    format!("{:<name_w$}", fit(label.info().name, name_w)),
                    name_style,
                ),
                Span::raw(" "),
                Span::styled("⣿".repeat(len), theme.miss),
                Span::raw(" ".repeat(room - len)),
                Span::raw(format!("{n:>4} ")),
            ])
        })
        .collect();
    if let Some((label, _)) = p.slips.get(view.slip) {
        let info = label.info();
        let drill = if on && view.drills {
            " · Enter drills it"
        } else {
            ""
        };
        lines.push(Line::styled(
            fit(&format!(" {}", info.tip), width),
            theme.text,
        ));
        lines.push(Line::styled(
            fit(&format!(" pack {}{drill}", info.pack), width),
            theme.dim,
        ));
    }
    Paragraph::new(lines).render(inner, buf);
}

/// Errors per 100 words over the last 12 weeks, and the error log's size.
fn trend_box(p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = boxed("trend".to_string(), theme);
    let inner = block.inner(area);
    block.render(area, buf);
    let rates: Vec<Option<f64>> = p.trend.iter().map(|w| w.rate()).collect();
    let top = rates.iter().flatten().fold(0.0_f64, |a, &b| a.max(b));
    let scaled: Vec<Option<f64>> = rates
        .iter()
        .map(|r| r.map(|r| if top > 0.0 { r / top } else { 0.0 }))
        .collect();
    let latest = rates
        .iter()
        .rev()
        .flatten()
        .next()
        .map_or("—".to_string(), |r| format!("{r:.1}"));
    let width = inner.width as usize;
    let log = p.log;
    let lines = vec![
        Line::from(vec![
            Span::raw(" per 100 words  "),
            // A falling line is good news: errors are misspellings, so red.
            Span::styled(spark(&scaled), theme.miss),
            Span::raw(format!("{latest:>6}")),
        ]),
        Line::raw(fit(
            &format!(" error log {} words · {} fixed", log.words, log.fixed),
            width,
        )),
        Line::styled(
            fit(
                &format!(" fixed this month {}", log.fixed_this_month),
                width,
            ),
            theme.meter,
        ),
    ];
    Paragraph::new(lines).render(inner, buf);
}

/// The words I keep missing: my last wrong spelling, how often, ✎ if I have a mnemonic.
fn offenders_box(view: &ProgressView, p: &Progress, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let on = view.panel == Panel::Offenders;
    let block = focused(format!("repeat offenders {}", p.offenders.len()), on, theme);
    let inner = block.inner(area);
    block.render(area, buf);
    if p.offenders.is_empty() {
        Paragraph::new(Line::styled(" none missed twice", theme.dim)).render(inner, buf);
        return;
    }
    let word_w = p
        .offenders
        .iter()
        .map(|o| o.headword.chars().count())
        .max()
        .unwrap_or(0);
    let rows = inner.height as usize;
    let skip = view.offender.saturating_sub(rows.saturating_sub(1));
    let width = inner.width as usize;
    let lines: Vec<Line> = p
        .offenders
        .iter()
        .enumerate()
        .skip(skip)
        .take(rows)
        .map(|(i, o)| {
            let style = if on && i == view.offender {
                theme.selection
            } else {
                theme.text
            };
            let mark = if o.has_mnemonic { " ✎" } else { "" };
            let wrong = o.last_wrong.clone().unwrap_or_default();
            let used = 1 + word_w + 2 + 4;
            Line::from(vec![
                Span::raw(" "),
                Span::styled(format!("{:<word_w$}", o.headword), style),
                Span::raw(format!(" ×{:<2}", o.misses)),
                Span::styled(fit(&wrong, width.saturating_sub(used + 2)), theme.miss),
                Span::styled(mark, theme.dim),
            ])
        })
        .collect();
    Paragraph::new(lines).render(inner, buf);
}

/// `▁▃▅·█`: one cell per value, `·` for none (the trend's 12 weeks in 12 cells).
fn spark(values: &[Option<f64>]) -> String {
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    values
        .iter()
        .map(|v| match v {
            None => '·',
            Some(f) => LEVELS[((f.clamp(0.0, 1.0) * 7.0).round() as usize).min(7)],
        })
        .collect()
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
    fn the_cursor_stays_in_its_panel() {
        let p = super::snapshots::sample(Range::Day);
        let mut view = ProgressView::new(Range::Day);
        view.move_by(9, &p);
        assert_eq!(view.scroll, 3, "4 words");
        view.move_by(-9, &p);
        assert_eq!(view.scroll, 0);
        view.next_panel(true);
        assert_eq!(view.panel, Panel::Slips);
        view.move_by(1, &p);
        assert_eq!((view.slip, view.scroll), (1, 0), "only the slips move");
        view.next_panel(true);
        view.next_panel(true);
        assert_eq!(view.panel, Panel::Words, "round again");
        view.next_panel(false);
        assert_eq!(view.panel, Panel::Offenders);
        view.switch();
        assert_eq!(
            (view.span, view.slip),
            (Range::Week, 0),
            "a new span starts at the top"
        );
        assert_eq!(ProgressView::slips().panel, Panel::Slips);
    }
}

#[cfg(test)]
mod snapshots {
    use super::*;
    use jiff::civil::date;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use spell_core::labels::Label;
    use spell_core::progress::{DayLine, Log, Offender, TrendWeek, WordLine};

    /// A day with some of everything, on fixed dates.
    pub(super) fn sample(span: Range) -> Progress {
        let to = date(2026, 10, 14);
        let from = match span {
            Range::Day => to,
            Range::Week => date(2026, 10, 8),
            Range::Month => date(2026, 9, 15),
            Range::All => date(2026, 9, 1),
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
            trend: (0..12)
                .map(|n| TrendWeek {
                    to: date(2026, 7, 22) + jiff::Span::new().days(7 * n),
                    words: [0, 0, 300, 250, 0, 400, 380, 500, 420, 610, 300, 450][n as usize],
                    errors: [0, 0, 12, 9, 0, 10, 8, 9, 6, 8, 3, 4][n as usize],
                })
                .collect(),
            log: Log {
                words: 42,
                fixed: 8,
                fixed_this_month: 3,
            },
            dictation: (40, 34),
            offenders: vec![
                Offender {
                    word_id: 1,
                    headword: "separate".into(),
                    misses: 4,
                    last_wrong: Some("seperate".into()),
                    has_mnemonic: true,
                },
                Offender {
                    word_id: 2,
                    headword: "rhythm".into(),
                    misses: 2,
                    last_wrong: Some("rythm".into()),
                    has_mnemonic: false,
                },
            ],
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
                    "Tab span · h l panel · q quit",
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

    #[test]
    fn snapshot_month_wide() {
        insta::assert_snapshot!(draw(Range::Month, 80, 28));
    }

    #[test]
    fn snapshot_all_time_wide() {
        insta::assert_snapshot!(draw(Range::All, 80, 28));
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
            trend: Vec::new(),
            log: Default::default(),
            offenders: Vec::new(),
            dictation: (0, 0),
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
