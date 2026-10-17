//! The writing editor: `:draft`, `:e <file>` and `spell check`.
//!
//! One [`Writing`] holds the multi-line editor, where its text came from (and so how
//! `:w` saves it), and what the check pass found. Flags are computed only when the
//! pass runs (`:check`, or on opening a file); they are hidden while I type, and a
//! flag whose word has been edited is dropped (`:check` finds it again if it's still
//! wrong).
//!
//! A file keeps its line endings and its final newline: the buffer holds plain `\n`
//! lines, and `:w` puts back what was there.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use jiff::Timestamp;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use serde::{Deserialize, Serialize};
use spell_core::check::{Flag, Kind, Pass};
use spell_core::writing::Targets;

use super::theme::Theme;
use crate::editor::{Editor, Pos, Spot};

/// Where the text came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// `:draft`: `:w` keeps it in the ledger.
    Draft {
        targets: Targets,
        started: Timestamp,
    },
    /// A file: `:w` writes it back.
    File { path: PathBuf, endings: Endings },
    /// `spell check -`: there's no file until `:w <path>` names one.
    Stdin { endings: Endings },
}

/// A draft as resuming keeps it (see `app/resume.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftPlace {
    /// Its `writings` row.
    pub id: i64,
    pub text: String,
    pub spot: Spot,
    pub targets: Targets,
    /// Seconds since it started: the timer goes on from here.
    pub elapsed: i64,
    /// What it's measured by so far (see [`Writing::counts`]).
    pub counted: Vec<(String, bool)>,
    pub accepted: Vec<String>,
    pub dismissed: Vec<String>,
    pub first_words: Option<usize>,
    /// It had flags on screen: they're found again.
    pub checked: bool,
    /// `:test`'s writing task, for this run.
    #[serde(default)]
    pub test_run: Option<i64>,
}

/// How a file ends its lines, so saving changes only what I changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Endings {
    pub crlf: bool,
    pub final_newline: bool,
}

impl Endings {
    /// The buffer's text and the endings of `text` as read. Only a file whose every
    /// line ends in CRLF counts as CRLF (vim's rule); in a mixed file the stray `\r`s
    /// stay in the text, so saving puts back exactly what was there.
    pub fn split(text: &str) -> (String, Endings) {
        let newlines = text.matches('\n').count();
        let crlf = newlines > 0 && text.matches("\r\n").count() == newlines;
        let text = if crlf {
            text.replace("\r\n", "\n")
        } else {
            text.to_string()
        };
        let final_newline = text.ends_with('\n');
        let body = text.strip_suffix('\n').unwrap_or(&text).to_string();
        (
            body,
            Endings {
                crlf,
                final_newline,
            },
        )
    }

    /// The buffer's text as the file should hold it.
    pub fn join(self, body: &str) -> String {
        let mut text = body.to_string();
        if self.final_newline {
            text.push('\n');
        }
        if self.crlf {
            text = text.replace('\n', "\r\n");
        }
        text
    }
}

pub struct Writing {
    pub editor: Editor,
    pub source: Source,
    /// The text as last saved (or opened): unsaved changes are any difference.
    pub saved: String,
    /// The `writings` row, if this session is measured (a text already measured isn't).
    pub writing_id: Option<i64>,
    /// The last pass's flags.
    pub flags: Vec<Flag>,
    /// Prose words at the first pass: what a checked text is measured by.
    pub first_words: Option<usize>,
    /// The flagged words that count for errors per 100 words, in lower case, and whether
    /// each is an Americanism: the first pass's, or every pass's for a draft.
    counted: HashMap<String, bool>,
    /// A draft, or a text that came empty: measured as it ends, over every pass.
    pub measure_at_end: bool,
    /// Words passed with `zg` (into my dictionary), in lower case.
    pub accepted: HashSet<String>,
    /// Traps passed with `zg`: fine in this text only.
    pub dismissed: HashSet<String>,
    /// The first screen row shown.
    scroll: usize,
    /// Opened by `spell check`: closing it quits the app.
    pub close_quits: bool,
    /// `:test`'s writing task, for this run: closing it with `:q` ends the test.
    pub test_run: Option<i64>,
}

impl Writing {
    fn new(editor: Editor, source: Source, saved: String) -> Writing {
        Writing {
            editor,
            source,
            saved,
            writing_id: None,
            flags: Vec::new(),
            first_words: None,
            counted: HashMap::new(),
            measure_at_end: false,
            accepted: HashSet::new(),
            dismissed: HashSet::new(),
            scroll: 0,
            close_quits: false,
            test_run: None,
        }
    }

    /// A new, empty draft, ready to type in.
    pub fn draft(targets: Targets, now: Timestamp) -> Writing {
        let mut editor = Editor::multi_line("");
        editor.handle(crate::key::Key::plain('i'));
        let mut draft = Writing::new(
            editor,
            Source::Draft {
                targets,
                started: now,
            },
            String::new(),
        );
        draft.measure_at_end = true;
        draft
    }

    /// `:test`'s writing task: a draft aiming at its words, with `body` already written
    /// (an unfinished task picked up again), ready to type at its end.
    pub fn test_task(run: i64, writing_id: i64, body: &str, now: Timestamp) -> Writing {
        let mut editor = Editor::multi_line(body);
        let last = editor.buffer().line_count() - 1;
        let end = editor.buffer().line_len(last);
        editor.return_to(Spot {
            line: last,
            col: end,
            typing: true,
        });
        let targets = Targets {
            words: Some(spell_core::test::WRITING_WORDS),
            secs: None,
        };
        let mut task = Writing::new(
            editor,
            Source::Draft {
                targets,
                started: now,
            },
            body.to_string(),
        );
        task.writing_id = Some(writing_id);
        task.measure_at_end = true;
        task.test_run = Some(run);
        task
    }

    /// What resuming keeps of a draft: all of it, unsaved changes too, since it's my own
    /// writing. `None` for anything else (a checked text is never kept).
    pub fn draft_place(&self, now: Timestamp) -> Option<DraftPlace> {
        let Source::Draft { targets, started } = &self.source else {
            return None;
        };
        let sorted = |set: &HashSet<String>| {
            let mut words: Vec<String> = set.iter().cloned().collect();
            words.sort();
            words
        };
        let mut counted: Vec<(String, bool)> = self
            .counted
            .iter()
            .map(|(w, &am)| (w.clone(), am))
            .collect();
        counted.sort();
        Some(DraftPlace {
            id: self.writing_id?,
            text: self.editor.text(),
            spot: self.editor.spot(),
            targets: *targets,
            elapsed: (now.as_second() - started.as_second()).max(0),
            counted,
            accepted: sorted(&self.accepted),
            dismissed: sorted(&self.dismissed),
            first_words: self.first_words,
            checked: !self.flags.is_empty(),
            test_run: self.test_run,
        })
    }

    /// A draft back from its place: `saved` is its text as `:w` last saved it, so
    /// changes made since are still unsaved. The timer goes on from where it was.
    pub fn from_place(place: DraftPlace, saved: String, now: Timestamp) -> Writing {
        let mut editor = Editor::multi_line(&place.text);
        editor.return_to(place.spot);
        let started =
            Timestamp::from_second(now.as_second().saturating_sub(place.elapsed)).unwrap_or(now);
        let mut draft = Writing::new(
            editor,
            Source::Draft {
                targets: place.targets,
                started,
            },
            saved,
        );
        draft.writing_id = Some(place.id);
        draft.measure_at_end = true;
        draft.counted = place.counted.into_iter().collect();
        draft.accepted = place.accepted.into_iter().collect();
        draft.dismissed = place.dismissed.into_iter().collect();
        draft.first_words = place.first_words;
        draft.test_run = place.test_run;
        draft
    }

    /// The text as last opened or saved, hashed: resuming reopens a file only if it
    /// still holds this.
    pub fn saved_hash(&self) -> String {
        format!("{:016x}", spell_core::writing::hash(&self.saved))
    }

    /// A file's text, or stdin's (no path).
    pub fn text(path: Option<PathBuf>, text: &str) -> Writing {
        let (body, endings) = Endings::split(text);
        let source = match path {
            Some(path) => Source::File { path, endings },
            None => Source::Stdin { endings },
        };
        let mut writing = Writing::new(Editor::multi_line(&body), source, body);
        writing.measure_at_end = writing.saved.trim().is_empty();
        writing
    }

    pub fn is_draft(&self) -> bool {
        matches!(self.source, Source::Draft { .. })
    }

    pub fn dirty(&self) -> bool {
        self.editor.text() != self.saved
    }

    /// The cursor's line and the number of lines, for the statusline.
    pub fn position(&self) -> (usize, usize) {
        (
            self.editor.cursor().line + 1,
            self.editor.buffer().line_count(),
        )
    }

    /// The statusline's name for it.
    pub fn name(&self) -> String {
        match &self.source {
            Source::Draft { .. } if self.test_run.is_some() => "test writing".into(),
            Source::Draft { .. } => "draft".into(),
            Source::File { path, .. } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            Source::Stdin { .. } => "stdin".into(),
        }
    }

    /// Takes in what a check pass found. The flags count for errors per 100 words when
    /// this pass measures the text: the first check, or any check of a draft.
    pub fn take_pass(&mut self, pass: Pass) {
        let measuring = self.first_words.is_none() || self.measure_at_end;
        self.first_words.get_or_insert(pass.words);
        self.flags = pass
            .flags
            .into_iter()
            .filter(|f| !self.dismissed.contains(&f.word.to_lowercase()))
            .collect();
        if measuring {
            for flag in &self.flags {
                let american = matches!(flag.kind, Kind::American { .. });
                self.counted.insert(flag.word.to_lowercase(), american);
            }
        }
    }

    /// (errors, americanisms) for errors per 100 words: the distinct words counted,
    /// less the ones I passed with `zg`. Only `zg` says "not a mistake".
    pub fn counts(&self) -> (usize, usize) {
        let kept = |w: &String| !self.accepted.contains(w) && !self.dismissed.contains(w);
        let errors = self
            .counted
            .iter()
            .filter(|(w, am)| !**am && kept(w))
            .count();
        let americanisms = self
            .counted
            .iter()
            .filter(|(w, am)| **am && kept(w))
            .count();
        (errors, americanisms)
    }

    /// Flags whose word is still where the pass found it.
    pub fn live_flags(&self) -> impl Iterator<Item = &Flag> {
        let buf = self.editor.buffer();
        self.flags.iter().filter(move |f| {
            f.line < buf.line_count()
                && buf
                    .line(f.line)
                    .get(f.start..f.end)
                    .is_some_and(|chars| chars.iter().copied().eq(f.word.chars()))
        })
    }

    /// Replaces the word at `start..end` of `line` (`z=`, `zw`): the flags after it
    /// on the line move with their words, so fixing one word keeps the others.
    pub fn replace_word(&mut self, line: usize, start: usize, end: usize, with: &str) {
        self.editor
            .replace(Pos::new(line, start), Pos::new(line, end), with);
        let delta = with.chars().count() as isize - (end - start) as isize;
        for flag in &mut self.flags {
            if flag.line == line && flag.start >= end {
                flag.start = flag.start.saturating_add_signed(delta);
                flag.end = flag.end.saturating_add_signed(delta);
            }
        }
    }

    /// The flag under `pos`, if any.
    pub fn flag_at(&self, pos: Pos) -> Option<&Flag> {
        self.live_flags()
            .find(|f| f.line == pos.line && (f.start..f.end).contains(&pos.col))
    }

    /// `]s` and `[s`: the next flag after `pos` (or before it), wrapping round.
    pub fn next_flag(&self, pos: Pos, forward: bool) -> Option<Pos> {
        let mut starts: Vec<Pos> = self
            .live_flags()
            .map(|f| Pos::new(f.line, f.start))
            .collect();
        starts.sort();
        if forward {
            starts
                .iter()
                .find(|&&p| p > pos)
                .or(starts.first())
                .copied()
        } else {
            starts
                .iter()
                .rev()
                .find(|&&p| p < pos)
                .or(starts.last())
                .copied()
        }
    }

    /// Draws the text, wrapped at word boundaries to the area's width, keeping the
    /// cursor in view. Returns where the cursor goes on screen.
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        theme: &Theme,
        show_flags: bool,
    ) -> (u16, u16) {
        let width = (area.width as usize).max(1);
        let height = (area.height as usize).max(1);
        self.editor.set_page(height);
        let text = self.editor.buffer();
        let rows: Vec<(usize, usize, usize)> = (0..text.line_count())
            .flat_map(|l| {
                wrap(text.line(l), width)
                    .into_iter()
                    .map(move |(s, e)| (l, s, e))
            })
            .collect();
        let cursor = self.editor.cursor();
        let cursor_row = rows
            .iter()
            .rposition(|&(l, s, _)| l == cursor.line && s <= cursor.col)
            .unwrap_or(0);
        if cursor_row < self.scroll {
            self.scroll = cursor_row;
        } else if cursor_row >= self.scroll + height {
            self.scroll = cursor_row + 1 - height;
        }

        let flags: Vec<&Flag> = if show_flags {
            self.live_flags().collect()
        } else {
            Vec::new()
        };
        let selection = self.editor.selection();
        let style_at = |line: usize, col: usize| -> Style {
            if let Some((a, b, lines)) = selection {
                let inside = if lines {
                    (a.line..=b.line).contains(&line)
                } else {
                    (a..=b).contains(&Pos::new(line, col))
                };
                if inside {
                    return theme.selection;
                }
            }
            match flags
                .iter()
                .find(|f| f.line == line && (f.start..f.end).contains(&col))
                .map(|f| &f.kind)
            {
                Some(Kind::NotAWord) => theme.flag_error,
                Some(Kind::American { .. }) => theme.flag_american,
                Some(Kind::Trap { .. }) => theme.flag_trap,
                None => theme.text,
            }
        };
        let text = self.editor.buffer();
        for (y, &(line, start, end)) in rows.iter().skip(self.scroll).take(height).enumerate() {
            let chars = text.line(line);
            let mut spans: Vec<Span> = Vec::new();
            let mut run = String::new();
            let mut run_style = None;
            for (col, &c) in chars.iter().enumerate().take(end).skip(start) {
                let style = style_at(line, col);
                if run_style.is_some_and(|s| s != style) {
                    spans.push(Span::styled(std::mem::take(&mut run), run_style.unwrap()));
                }
                run_style = Some(style);
                // A tab shows as one space: the terminal would draw nothing for it.
                run.push(if c == '\t' { ' ' } else { c });
            }
            if let Some(style) = run_style {
                spans.push(Span::styled(run, style));
            }
            let row = Rect {
                y: area.y + y as u16,
                height: 1,
                ..area
            };
            Line::from(spans).style(theme.text).render(row, buf);
        }
        let (line, start, _) = rows[cursor_row];
        let x: usize = self.editor.buffer().line(line)[start..cursor.col.max(start)]
            .iter()
            .map(|&c| cells(c))
            .sum();
        let x = x.min(width - 1);
        (
            area.x + x as u16,
            area.y + (cursor_row - self.scroll) as u16,
        )
    }
}

/// How many screen cells a character takes, as ratatui draws it: 2 for wide ones (CJK,
/// most emoji), 0 for combining marks, and 1 for a tab (drawn as a space).
pub(super) fn cells(c: char) -> usize {
    if c == '\t' {
        1
    } else {
        Span::raw(c.to_string()).width()
    }
}

/// A line's screen rows: (start, end) columns, each at most `width` cells wide, broken
/// after a blank where possible. An empty line is one empty row.
fn wrap(line: &[char], width: usize) -> Vec<(usize, usize)> {
    let mut rows = Vec::new();
    let (mut start, mut used, mut i) = (0, 0, 0);
    while i < line.len() {
        let w = cells(line[i]);
        if used + w > width && i > start {
            // Break after the last blank in the row, or else just before this one.
            let at = (start + 1..=i)
                .rev()
                .find(|&j| line[j - 1].is_whitespace())
                .unwrap_or(i);
            rows.push((start, at));
            start = at;
            used = line[start..i].iter().map(|&c| cells(c)).sum();
            continue;
        }
        used += w;
        i += 1;
    }
    rows.push((start, line.len()));
    rows
}

/// `:draft 15m 200w`: an optional time and word target, in either order.
pub fn parse_targets(args: &str) -> Result<Targets, String> {
    let mut targets = Targets::default();
    for arg in args.split_whitespace() {
        let unit = arg.chars().last().unwrap_or_default();
        let number = &arg[..arg.len() - unit.len_utf8()];
        let n: u32 = number
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("not a target: {arg} (try 15m or 200w)"))?;
        match unit {
            'm' => targets.secs = Some(n.saturating_mul(60)),
            'w' => targets.words = Some(n),
            _ => return Err(format!("not a target: {arg} (try 15m or 200w)")),
        }
    }
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_round_trip() {
        for text in [
            "one\ntwo\n",
            "one\r\ntwo\r\n",
            "no newline",
            "",
            "\n",
            "a\r\nb",
            // Mixed: the CRLF line keeps its \r, the others stay LF.
            "a\r\nb\nc\n",
        ] {
            let (body, endings) = Endings::split(text);
            if endings.crlf {
                assert!(!body.contains('\r'), "{text:?}");
            }
            assert_eq!(endings.join(&body), text, "{text:?}");
        }
    }

    #[test]
    fn wrapping_breaks_after_blanks() {
        let line: Vec<char> = "the quick brown fox".chars().collect();
        assert_eq!(wrap(&line, 10), [(0, 10), (10, 19)]);
        assert_eq!(wrap(&line, 19), [(0, 19)]);
        let long: Vec<char> = "abcdefghij".chars().collect();
        assert_eq!(
            wrap(&long, 4),
            [(0, 4), (4, 8), (8, 10)],
            "no blank: a hard break"
        );
        assert_eq!(wrap(&[], 4), [(0, 0)]);
        let wide: Vec<char> = "日本語 です".chars().collect();
        assert_eq!(
            wrap(&wide, 6),
            [(0, 3), (3, 6)],
            "three wide letters fill six cells"
        );
        assert_eq!(
            wrap(&wide, 5),
            [(0, 2), (2, 4), (4, 6)],
            "a fourth cell won't fit"
        );
    }

    #[test]
    fn targets() {
        assert_eq!(parse_targets("").unwrap(), Targets::default());
        assert_eq!(
            parse_targets("200w 15m").unwrap(),
            Targets {
                words: Some(200),
                secs: Some(900)
            }
        );
        assert!(parse_targets("15x").is_err());
        assert!(parse_targets("15é").is_err(), "not a panic");
        assert!(parse_targets("–").is_err());
        assert!(parse_targets("0m").is_err());
        assert!(parse_targets("m").is_err());
    }

    #[test]
    fn flags_go_stale_when_their_word_changes() {
        let mut w = Writing::text(None, "I recieve it\nand teh rest");
        w.take_pass(Pass {
            words: 6,
            flags: vec![
                Flag {
                    line: 0,
                    start: 2,
                    end: 9,
                    word: "recieve".into(),
                    kind: Kind::NotAWord,
                },
                Flag {
                    line: 1,
                    start: 4,
                    end: 7,
                    word: "teh".into(),
                    kind: Kind::NotAWord,
                },
            ],
        });
        assert_eq!(w.live_flags().count(), 2);
        assert_eq!(w.next_flag(Pos::new(0, 0), true), Some(Pos::new(0, 2)));
        assert_eq!(w.next_flag(Pos::new(0, 2), true), Some(Pos::new(1, 4)));
        assert_eq!(
            w.next_flag(Pos::new(1, 4), true),
            Some(Pos::new(0, 2)),
            "wraps"
        );
        assert_eq!(w.next_flag(Pos::new(0, 2), false), Some(Pos::new(1, 4)));
        // Fixing a word keeps the flags after it on its line.
        let mut two = Writing::text(None, "a color and teh end");
        two.take_pass(Pass {
            words: 5,
            flags: vec![
                Flag {
                    line: 0,
                    start: 2,
                    end: 7,
                    word: "color".into(),
                    kind: Kind::NotAWord,
                },
                Flag {
                    line: 0,
                    start: 12,
                    end: 15,
                    word: "teh".into(),
                    kind: Kind::NotAWord,
                },
            ],
        });
        two.replace_word(0, 2, 7, "colour");
        assert_eq!(two.editor.text(), "a colour and teh end");
        assert_eq!(two.live_flags().map(|f| f.start).collect::<Vec<_>>(), [13]);
        w.editor.replace(Pos::new(0, 2), Pos::new(0, 9), "receive");
        assert_eq!(w.live_flags().count(), 1, "the fixed word's flag is gone");
        assert_eq!(w.counts(), (2, 0), "but it was an error");
        w.accepted.insert("teh".into());
        assert_eq!(w.counts(), (1, 0));
        // Only the first check measures a checked text.
        w.take_pass(Pass {
            words: 6,
            flags: vec![Flag {
                line: 1,
                start: 0,
                end: 3,
                word: "and".into(),
                kind: Kind::American {
                    british: "and".into(),
                },
            }],
        });
        assert_eq!(w.counts(), (1, 0));
    }
}
