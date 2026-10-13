//! The `:words` list and the word view.
//!
//! ```text
//! ⊘ accommodate        new
//!   colour             due in 3 days · 1 miss
//! ▸ ephemeral          due today · captured
//! ```
//!
//! A suspended word shows `⊘`. `dd` toggles that; nothing is ever deleted from
//! here, so a word's history stays.

use jiff::civil::Date;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use spell_core::words::{Details, Row};

use super::practice::wrap;
use super::theme::Theme;

pub struct WordsList {
    pub rows: Vec<Row>,
    pub selected: usize,
    /// The first row on screen.
    top: usize,
    /// The search shown highlighted, until Esc clears it.
    pub search: Option<String>,
    /// The last word `dd` changed, for `u`.
    pub last_toggled: Option<i64>,
    /// Rows on screen at the last draw: what Ctrl-d moves by.
    height: usize,
}

impl WordsList {
    pub fn new(rows: Vec<Row>) -> WordsList {
        WordsList {
            rows,
            selected: 0,
            top: 0,
            search: None,
            last_toggled: None,
            height: 10,
        }
    }

    pub fn selected_row(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Moves the selection by `n` rows (negative is up), staying in the list.
    pub fn move_by(&mut self, n: isize) {
        let last = self.rows.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(n).min(last);
    }

    pub fn half_page(&self) -> isize {
        (self.height / 2).max(1) as isize
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.rows.len().saturating_sub(1);
    }

    /// Selects the next (or previous) word containing `query`, wrapping round.
    /// Returns whether one was found.
    pub fn find(&mut self, query: &str, forward: bool) -> bool {
        let n = self.rows.len();
        let query = query.to_lowercase();
        let matches = |i: usize| self.rows[i].headword.to_lowercase().contains(&query);
        let found = (1..=n)
            .map(|step| {
                if forward {
                    (self.selected + step) % n
                } else {
                    (self.selected + n * step - step) % n
                }
            })
            .find(|&i| matches(i));
        if let Some(i) = found {
            self.selected = i;
        }
        found.is_some()
    }

    /// `12/240`.
    pub fn position(&self) -> (usize, usize) {
        (self.selected + 1, self.rows.len())
    }

    /// Replaces the rows (after a change), keeping the same word selected if it's
    /// still there.
    pub fn reload(&mut self, rows: Vec<Row>) {
        let keep = self.selected_row().map(|r| r.word_id);
        self.rows = rows;
        if let Some(i) = keep.and_then(|id| self.rows.iter().position(|r| r.word_id == id)) {
            self.selected = i;
        }
        self.move_by(0);
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, theme: &Theme, today: Date) {
        self.height = area.height as usize;
        if self.rows.is_empty() {
            Paragraph::new("No words yet · o to capture one")
                .style(theme.dim)
                .render(area, buf);
            return;
        }
        // Keep the selection on screen.
        let height = self.height.max(1);
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + height {
            self.top = self.selected + 1 - height;
        }
        let query = self.search.as_ref().map(|q| q.to_lowercase());
        let lines: Vec<Line> = self.rows[self.top..]
            .iter()
            .take(height)
            .enumerate()
            .map(|(i, row)| {
                let selected = self.top + i == self.selected;
                let found = query
                    .as_ref()
                    .is_some_and(|q| row.headword.to_lowercase().contains(q));
                let marker = match (selected, row.suspended) {
                    (true, _) => "▸ ",
                    (false, true) => "⊘ ",
                    (false, false) => "  ",
                };
                let word_style = match (selected, found) {
                    (true, _) => theme.heading,
                    (false, true) => theme.search_match,
                    (false, false) => theme.text,
                };
                Line::from(vec![
                    Span::raw(marker),
                    Span::styled(format!("{:<20}", row.headword), word_style),
                    Span::styled(format!(" {}", describe(row, today)), theme.dim),
                ])
            })
            .collect();
        Paragraph::new(lines).style(theme.text).render(area, buf);
    }
}

/// `due in 3 days · 1 miss · captured`.
fn describe(row: &Row, today: Date) -> String {
    let mut parts = Vec::new();
    if row.suspended {
        parts.push("⊘ suspended".to_string());
    }
    parts.push(due(row.due_day, today));
    if row.misses > 0 {
        parts.push(count(row.misses, "miss", "misses"));
    }
    if row.captured {
        parts.push("captured".into());
    }
    parts.join(" · ")
}

/// `new`, `due today`, `due tomorrow`, `due in 3 days`.
fn due(day: Option<Date>, today: Date) -> String {
    match day {
        None => "new".to_string(),
        Some(day) if day <= today => "due today".to_string(),
        Some(day) => match today.until(day).map(|s| s.get_days()).unwrap_or(0) {
            1 => "due tomorrow".to_string(),
            n => format!("due in {n} days"),
        },
    }
}

/// `1 miss`, `2 misses`.
fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The word view's lines, wrapped to `width`.
pub fn word_lines(d: &Details, theme: &Theme, width: usize, today: Date) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut text = |text: &str, style| {
        for line in wrap(text, width) {
            lines.push(Line::from(Span::styled(line, style)));
        }
    };
    text(d.syllables.as_deref().unwrap_or(&d.headword), theme.heading);
    match (&d.pos, &d.definition) {
        (Some(pos), Some(def)) => text(&format!("{pos} · {def}"), theme.text),
        (None, Some(def)) => text(def, theme.text),
        (Some(pos), None) => text(pos, theme.text),
        (None, None) => text("no definition", theme.dim),
    }
    text("", theme.text);
    if let Some(sentence) = &d.captured_sentence {
        let source = d
            .captured_source
            .as_ref()
            .map_or(String::new(), |s| format!(" ({s})"));
        text(&format!("“{sentence}”{source}"), theme.text);
    }
    if let Some(example) = &d.example {
        text(example, theme.text);
    }
    if let Some(tip) = &d.tip {
        text(tip, theme.text);
    }
    if let Some(mnemonic) = &d.mnemonic {
        text(&format!("mnemonic: {mnemonic}"), theme.text);
    }
    text("", theme.text);
    let mut stats = vec![
        count(d.reviews, "review", "reviews"),
        count(d.misses, "miss", "misses"),
    ];
    if let Some(last) = &d.last_wrong {
        stats.push(format!("last wrong: {last}"));
    }
    if let Some(s) = d.stability {
        stats.push(format!("stability {s:.0} days"));
    }
    stats.push(due(
        d.due_day.as_deref().and_then(|d| d.parse().ok()),
        today,
    ));
    if d.suspended {
        stats.push("⊘ suspended".into());
    }
    text(&stats.join(" · "), theme.dim);
    if !d.tags.is_empty() {
        text(&format!("packs and tags: {}", d.tags.join(", ")), theme.dim);
    }
    text("", theme.text);
    text(
        "gm mnemonic · gs syllables · dd suspend · q back",
        theme.dim,
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn row(id: i64, word: &str) -> Row {
        Row {
            word_id: id,
            headword: word.into(),
            captured: false,
            suspended: false,
            due_day: None,
            reviewed: false,
            misses: 0,
        }
    }

    #[test]
    fn find_wraps_round_both_ways() {
        let mut list = WordsList::new(vec![row(1, "colour"), row(2, "centre"), row(3, "metre")]);
        assert!(list.find("tre", true));
        assert_eq!(list.selected, 1);
        assert!(list.find("tre", true));
        assert_eq!(list.selected, 2);
        assert!(list.find("tre", true), "wraps to the top");
        assert_eq!(list.selected, 1);
        assert!(list.find("col", false));
        assert_eq!(list.selected, 0);
        assert!(!list.find("zzz", true));
    }

    #[test]
    fn rows_say_when_they_are_due() {
        let today = date(2026, 10, 14);
        let mut r = row(1, "colour");
        assert_eq!(describe(&r, today), "new");
        r.due_day = Some(date(2026, 10, 17));
        r.misses = 2;
        r.captured = true;
        assert_eq!(describe(&r, today), "due in 3 days · 2 misses · captured");
        r.due_day = Some(today);
        r.suspended = true;
        assert_eq!(
            describe(&r, today),
            "⊘ suspended · due today · 2 misses · captured"
        );
    }

    #[test]
    fn reload_keeps_the_selected_word() {
        let mut list = WordsList::new(vec![row(1, "a"), row(2, "b"), row(3, "c")]);
        list.selected = 2;
        list.reload(vec![row(0, "0"), row(1, "a"), row(2, "b"), row(3, "c")]);
        assert_eq!(list.selected_row().unwrap().word_id, 3);
    }
}
