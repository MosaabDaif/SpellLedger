//! The learning list (`:learning`, `spell learn` with no word): an editor where I type
//! many words, one per line, and beside it what each will be: its definition, the
//! sentence its card shows first, and anything to fix. See `spell_core::learning`.
//!
//! The list is checked when I leave INSERT (Esc) and on `:check`, never while I type.

use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use spell_core::capture::Added;
use spell_core::learning::{Entry, Status, Warning};

use super::app::fit;
use super::theme::Theme;
use super::writing::cells;
use crate::editor::{Editor, Pos};

pub struct Learning {
    pub editor: Editor,
    /// What the last check found, one entry per word line.
    pub entries: Vec<Entry>,
    /// Suggestions already worked out, by word: they scan the whole word list.
    pub known: HashMap<String, Vec<String>>,
    /// The first line of the editor shown.
    scroll: usize,
}

impl Learning {
    /// The list as I left it (empty for a new one), ready to type at its end.
    pub fn new(text: &str) -> Learning {
        let mut editor = Editor::multi_line(text);
        let last = editor.buffer().line_count() - 1;
        editor.set_cursor(Pos::new(last, 0));
        // `o` on a list with words, `i` on an empty one: either way I'm typing a word.
        let key = if text.trim().is_empty() { 'i' } else { 'o' };
        editor.handle(crate::key::Key::plain(key));
        Learning {
            editor,
            entries: Vec::new(),
            known: HashMap::new(),
            scroll: 0,
        }
    }

    /// The list as resuming left it: its editor, cursor and mode as they were.
    pub fn with_editor(editor: Editor) -> Learning {
        Learning {
            editor,
            entries: Vec::new(),
            known: HashMap::new(),
            scroll: 0,
        }
    }

    /// The entry for the editor's line `line`, if it has a word.
    pub fn entry_at(&self, line: usize) -> Option<&Entry> {
        self.entries.iter().find(|e| e.line == line)
    }

    /// `]s`, `[s`: the next line with something to see to, wrapping round.
    pub fn next_problem(&self, from: usize, forward: bool) -> Option<usize> {
        let mut lines: Vec<usize> = self
            .entries
            .iter()
            .filter(|e| has_problem(e))
            .map(|e| e.line)
            .collect();
        lines.sort();
        if forward {
            lines.iter().find(|&&l| l > from).or(lines.first()).copied()
        } else {
            lines
                .iter()
                .rev()
                .find(|&&l| l < from)
                .or(lines.last())
                .copied()
        }
    }

    /// The statusline's name: `learning 8 words · 7 ready · 1 to fix`.
    pub fn status(&self) -> String {
        let words = self.entries.len();
        let to_fix = self.entries.iter().filter(|e| !e.ready()).count();
        let s = if words == 1 { "" } else { "s" };
        let mut text = format!("learning {words} word{s}");
        if words > 0 {
            text.push_str(&format!(" · {} ready", words - to_fix));
        }
        if to_fix > 0 {
            text.push_str(&format!(" · {to_fix} to fix"));
        }
        text
    }

    /// Draws the editor and the entries: side by side from 90 columns, else the
    /// editor above. Returns where the cursor goes.
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        theme: &Theme,
        typing: bool,
    ) -> (u16, u16) {
        let (list, panel) = if area.width >= 90 {
            let left = area.width * 2 / 5;
            (
                Rect {
                    width: left - 2,
                    ..area
                },
                Rect {
                    x: area.x + left,
                    width: area.width - left,
                    ..area
                },
            )
        } else {
            let top = (area.height / 3).max(4).min(area.height);
            (
                Rect {
                    height: top,
                    ..area
                },
                Rect {
                    y: area.y + top + 1,
                    height: area.height.saturating_sub(top + 1),
                    ..area
                },
            )
        };
        let cursor = self.render_list(list, buf, theme, typing);
        self.render_entries(panel, buf, theme);
        cursor
    }

    /// The editor: one word per line, a misspelt word underlined when I'm not typing.
    fn render_list(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        theme: &Theme,
        typing: bool,
    ) -> (u16, u16) {
        let height = (area.height as usize).max(1);
        let width = (area.width as usize).max(1);
        self.editor.set_page(height);
        let cursor = self.editor.cursor();
        if cursor.line < self.scroll {
            self.scroll = cursor.line;
        } else if cursor.line >= self.scroll + height {
            self.scroll = cursor.line + 1 - height;
        }
        let text = self.editor.buffer();
        for (y, line) in (self.scroll..text.line_count()).take(height).enumerate() {
            let chars: String = text.line(line).iter().collect();
            let misspelt = !typing && self.entry_at(line).is_some_and(|e| !e.ready());
            let style = if misspelt {
                theme.flag_error
            } else {
                theme.text
            };
            let row = Rect {
                y: area.y + y as u16,
                height: 1,
                ..area
            };
            Line::from(Span::styled(fit(&chars, width), style))
                .style(theme.text)
                .render(row, buf);
        }
        let before: usize = text.line(cursor.line)[..cursor.col.min(text.line_len(cursor.line))]
            .iter()
            .map(|&c| cells(c))
            .sum();
        (
            area.x + before.min(width - 1) as u16,
            area.y + (cursor.line - self.scroll) as u16,
        )
    }

    /// Each word's card-to-be, the one on the cursor's line kept in view.
    fn render_entries(&self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        if area.height == 0 {
            return;
        }
        let width = area.width as usize;
        let here = self.editor.cursor().line;
        let mut lines: Vec<Line> = Vec::new();
        // Where each entry starts, and which one is on the cursor's line: the panel
        // scrolls by whole entries, so none is cut in half at the top.
        let mut starts = Vec::new();
        let mut current = 0;
        if self.entries.is_empty() {
            lines.push(Line::from(Span::styled(
                "One word per line (word | my sentence | source). Esc checks them; :learn learns them.",
                theme.dim,
            )));
        }
        for entry in &self.entries {
            if entry.line == here {
                current = starts.len();
            }
            starts.push(lines.len());
            lines.extend(entry_lines(entry, theme, width));
            lines.push(Line::default());
        }
        let height = area.height as usize;
        // The earliest entry start that still shows the whole current entry.
        let end = starts.get(current + 1).copied().unwrap_or(lines.len());
        let scroll = starts
            .iter()
            .copied()
            .find(|&s| end - s <= height)
            .unwrap_or_else(|| starts.get(current).copied().unwrap_or(0));
        for (y, line) in lines.into_iter().skip(scroll).take(height).enumerate() {
            let row = Rect {
                y: area.y + y as u16,
                height: 1,
                ..area
            };
            line.style(theme.text).render(row, buf);
        }
    }
}

/// Something to see to on this line: a misspelling, or a warning worth a look.
fn has_problem(entry: &Entry) -> bool {
    !entry.ready()
        || entry.warnings.iter().any(|w| {
            matches!(
                w,
                Warning::NoDefinition
                    | Warning::NoSentence
                    | Warning::SentenceMissesWord
                    | Warning::Duplicate
                    | Warning::AlreadyYours(Some(Added::Full))
            )
        })
}

/// One entry, as the panel shows it, each line cut to `width`.
fn entry_lines(entry: &Entry, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let cut = |text: String| fit(&text, width);
    let (mark, mark_style) = match &entry.status {
        Status::Misspelt { .. } => ("✗ ", theme.miss),
        _ if has_problem(entry) => ("! ", theme.flag_american),
        _ => ("✓ ", theme.good),
    };
    let mut head = vec![
        Span::styled(mark, mark_style),
        Span::styled(entry.headword.clone(), theme.heading),
    ];
    if let Status::American { typed } = &entry.status {
        head.push(Span::styled(format!(" (you typed {typed})"), theme.dim));
    }
    let mut lines = vec![Line::from(head)];
    let note =
        |text: String, style: Style| Line::from(Span::styled(cut(format!("  {text}")), style));
    if let Status::Misspelt { suggestions } = &entry.status {
        let fix = if suggestions.is_empty() {
            "not in the British word list".to_string()
        } else {
            format!(
                "not in the British word list · {} · z= picks one",
                suggestions.join(", ")
            )
        };
        lines.push(note(fix, theme.miss));
        return lines;
    }
    if let Some(sense) = &entry.definition {
        lines.push(note(
            format!("{}: {}", sense.pos, sense.definition),
            theme.text,
        ));
    }
    if let Some(sentence) = &entry.shown {
        lines.push(note(sentence.clone(), theme.dim));
    }
    for warning in &entry.warnings {
        let text = match warning {
            Warning::NoDefinition => "! no definition",
            Warning::NoSentence => "! no sentence yet",
            Warning::SentenceMissesWord => "! my sentence doesn't contain the word",
            Warning::Duplicate => "! twice in the list",
            Warning::AlreadyYours(Some(Added::Yes)) => "already yours: sentence added",
            Warning::AlreadyYours(Some(Added::Full)) => "already yours: sentences full",
            Warning::AlreadyYours(_) => "already yours",
            Warning::NoDictionary => "! no dictionary data: nothing checked",
        };
        lines.push(note(text.to_string(), theme.dim));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_list_opens_ready_to_type() {
        let empty = Learning::new("");
        assert!(empty.editor.mode().is_typing());
        let kept = Learning::new("recieve");
        assert_eq!(kept.editor.text(), "recieve\n", "a new line after my words");
        assert_eq!(kept.editor.cursor(), Pos::new(1, 0));
    }
}
