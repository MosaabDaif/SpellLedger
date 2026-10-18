//! `:help` and `?`: a scrollable page generated from the live command table, keymap
//! and options, so it never goes out of date.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use spell_core::options::{OPTIONS, Options};
use spell_core::paths::Paths;

use super::commands::COMMANDS;
use super::keys::{Context, Keymap};
use super::theme::Theme;
use crate::config::Config;
use crate::editor::{INSERT_KEYS, NORMAL_KEYS, VISUAL_KEYS, WRITING_INSERT_KEYS, WRITING_KEYS};

/// The help's sections, in order: `:help <section>` jumps to one.
pub const SECTIONS: &[&str] = &["start", "commands", "keys", "options", "config", "about"];

/// Width of the key column. Longer keys push their description to the next line.
const KEY_WIDTH: usize = 22;

#[derive(Clone, Debug, PartialEq, Eq)]
enum HelpLine {
    Blank,
    Heading(String),
    /// A dim sub-heading or aside.
    Note(String),
    Text(String),
    Entry {
        keys: String,
        desc: String,
    },
}

impl HelpLine {
    /// The words `/` searches.
    fn plain(&self) -> String {
        match self {
            HelpLine::Blank => String::new(),
            HelpLine::Heading(s) | HelpLine::Note(s) | HelpLine::Text(s) => s.clone(),
            HelpLine::Entry { keys, desc } => format!("{keys} {desc}"),
        }
    }
}

/// The help text as logical lines, plus where each topic starts.
pub struct HelpDoc {
    lines: Vec<HelpLine>,
    topics: Vec<(String, usize)>,
}

impl HelpDoc {
    pub fn build(keymap: &Keymap, options: &Options, config: &Config, paths: &Paths) -> HelpDoc {
        let mut doc = HelpDoc {
            lines: Vec::new(),
            topics: Vec::new(),
        };
        let entry = |keys: &str, desc: &str| HelpLine::Entry {
            keys: keys.to_string(),
            desc: desc.to_string(),
        };

        doc.lines.push(HelpLine::Heading(
            "Spell Ledger help · q closes · / searches".into(),
        ));
        doc.lines.push(HelpLine::Blank);

        doc.topic("start");
        doc.lines.push(HelpLine::Heading("Start here".into()));
        doc.lines.extend([
            entry("letters, Enter", "type the word, then Enter to answer"),
            entry("Backspace", "fix a letter; fixing before Enter is free"),
            entry("Esc", "vim keys (NORMAL mode); i to type again"),
            entry(":q Enter", "quit; every answer is already saved"),
            entry("? or :help", "this help"),
            HelpLine::Note(":commands work while typing too: an answer never contains ':'.".into()),
            HelpLine::Blank,
        ]);

        doc.topic("commands");
        doc.lines.push(HelpLine::Heading("Commands".into()));
        for c in COMMANDS {
            doc.topic(c.name);
            let keys = if c.args.is_empty() {
                format!(":{}", c.abbreviated())
            } else {
                format!(":{} {}", c.abbreviated(), c.args)
            };
            let summary = match c.arrives {
                Some(milestone) => format!("{} (from {milestone})", c.summary),
                None => c.summary.to_string(),
            };
            doc.lines.push(entry(&keys, &summary));
        }
        doc.lines.push(HelpLine::Note(
            "The part in brackets is optional: :se[t] is :se or :set. Tab completes.".into(),
        ));
        doc.lines.push(HelpLine::Blank);

        doc.topic("keys");
        doc.lines.push(HelpLine::Heading("Keys".into()));
        for context in Context::ALL {
            doc.lines.push(HelpLine::Note(context.title().into()));
            for (keys, desc) in keymap.help_rows(context) {
                doc.lines.push(entry(&keys, desc));
            }
            // The editors' own editing keys come from the editor's tables.
            let editing: &[&[(&str, &str)]] = match context {
                Context::Typing => &[INSERT_KEYS],
                Context::Answer => &[NORMAL_KEYS],
                Context::WritingTyping => &[INSERT_KEYS, WRITING_INSERT_KEYS],
                Context::Writing => &[NORMAL_KEYS, WRITING_KEYS],
                Context::Learning => &[NORMAL_KEYS, WRITING_KEYS],
                Context::TestTyping => &[INSERT_KEYS],
                Context::Test => &[NORMAL_KEYS],
                Context::ListenTyping => &[INSERT_KEYS],
                Context::Listen => &[NORMAL_KEYS],
                _ => &[],
            };
            for (keys, desc) in editing.iter().copied().flatten() {
                doc.lines.push(entry(keys, desc));
            }
            if context == Context::Writing {
                doc.lines
                    .push(HelpLine::Note("Selecting (VISUAL: v, V)".into()));
                for (keys, desc) in VISUAL_KEYS {
                    doc.lines.push(entry(keys, desc));
                }
            }
        }
        doc.lines.extend([
            HelpLine::Note(format!(
                "<leader> is {}. Ctrl-[ is Esc.",
                leader_name(options.leader)
            )),
            HelpLine::Note("Esc slow in tmux? Put `set -sg escape-time 10` in tmux.conf.".into()),
            HelpLine::Blank,
        ]);

        doc.topic("options");
        doc.lines.push(HelpLine::Heading("Options".into()));
        doc.lines.push(HelpLine::Note(
            "Set in init.lua (s.opt.name = value) or for this session with :set name=value.".into(),
        ));
        for info in OPTIONS {
            doc.topic(info.name);
            let value = options.get(info.name).unwrap_or_default();
            doc.lines.push(entry(
                &format!("{} = {value}", info.name),
                &format!("{}; {}", info.summary, info.expected),
            ));
        }
        doc.lines.push(HelpLine::Blank);

        doc.topic("config");
        doc.lines.push(HelpLine::Heading("Config".into()));
        doc.lines.push(HelpLine::Note(
            "init.lua is read at start-up and by :source.".into(),
        ));
        if config.problems.is_empty() {
            doc.lines.push(HelpLine::Text("No problems.".into()));
        }
        for problem in &config.problems {
            doc.lines.push(HelpLine::Text(format!("E: {problem}")));
        }
        if !config.mappings.is_empty() {
            doc.lines.push(HelpLine::Note(
                "Key mappings (read now, used from M1):".into(),
            ));
            for m in &config.mappings {
                doc.lines
                    .push(entry(&m.lhs, &format!("{} mode: {}", m.mode, m.rhs)));
            }
        }

        doc.lines.push(HelpLine::Blank);

        doc.topic("about");
        doc.lines.push(HelpLine::Heading("About".into()));
        doc.lines.extend([
            HelpLine::Text(format!(
                "Spell Ledger {}. Offline and private: nothing leaves this machine.",
                env!("CARGO_PKG_VERSION")
            )),
            entry("ledger", &paths.db_file.display().to_string()),
            entry("history", &paths.history_file.display().to_string()),
            entry(
                "config",
                &if paths.config_file.exists() {
                    paths.config_file.display().to_string()
                } else {
                    format!("{} (none yet)", paths.config_file.display())
                },
            ),
            entry(
                "dictionary",
                &if paths.lex_file.exists() {
                    paths.lex_file.display().to_string()
                } else {
                    format!("{} (none: see `spell data`)", paths.lex_file.display())
                },
            ),
            HelpLine::Blank,
            HelpLine::Note("The dictionary data, with thanks:".into()),
            HelpLine::Text(
                "Hunspell en_GB word lists (SCOWL) and VarCon, © Kevin Atkinson and others, \
                 under their own permissive licences."
                    .into(),
            ),
            HelpLine::Text(
                "Open English WordNet, © its contributors, CC BY 4.0, https://en-word.net".into(),
            ),
            HelpLine::Text(
                "British hyphenation patterns from LibreOffice's dictionaries, MPL-2.0.".into(),
            ),
            HelpLine::Text(
                "Example sentences from Tatoeba, https://tatoeba.org, CC BY 2.0 FR, respelt British."
                    .into(),
            ),
            HelpLine::Text(
                "More from the Leipzig Corpora Collection (English news 2024), \
                 https://wortschatz.uni-leipzig.de, CC BY-NC 4.0: for non-commercial use only."
                    .into(),
            ),
        ]);
        doc
    }

    /// Marks the next line as the start of `name`.
    fn topic(&mut self, name: &str) {
        self.topics.push((name.to_string(), self.lines.len()));
    }

    /// The line where a topic starts: an exact name, else the first topic it prefixes.
    fn find_topic(&self, query: &str) -> Option<usize> {
        // `:help :set` is how vim names commands; the topic is plain `set`.
        let query = query.strip_prefix(':').unwrap_or(query);
        let exact = self.topics.iter().find(|(name, _)| name == query);
        exact
            .or_else(|| self.topics.iter().find(|(name, _)| name.starts_with(query)))
            .map(|&(_, line)| line)
    }
}

/// The open help page: the document and how far it's scrolled.
pub struct HelpView {
    doc: HelpDoc,
    /// First visible row, in wrapped rows at the last render's width.
    top: usize,
    /// The logical line the last search or topic jump landed on.
    marked: Option<usize>,
    /// A logical line to bring to the top at the next render. Rows depend on the width,
    /// which is only known when drawing, so jumps are settled there.
    jump: Option<usize>,
    /// Size of the last render; 0×0 until the first frame.
    width: usize,
    height: usize,
}

pub enum SearchResult {
    Found,
    Wrapped,
    NotFound,
}

impl HelpView {
    pub fn new(doc: HelpDoc) -> HelpView {
        HelpView {
            doc,
            top: 0,
            marked: None,
            jump: None,
            width: 0,
            height: 0,
        }
    }

    /// Swaps in a rebuilt document (after `:set`), keeping the scroll position.
    pub fn replace_doc(&mut self, doc: HelpDoc) {
        self.doc = doc;
        self.marked = None;
        self.top = self.top.min(self.max_top());
    }

    /// Jumps to a topic. Returns false if there's no such topic.
    pub fn open_topic(&mut self, topic: &str) -> bool {
        match self.doc.find_topic(topic) {
            Some(line) => {
                self.jump_to(line);
                true
            }
            None => false,
        }
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let top = self.top.saturating_add_signed(delta);
        self.top = top.min(self.max_top());
    }

    pub fn half_page(&self) -> isize {
        (self.height / 2).max(1) as isize
    }

    pub fn scroll_to_top(&mut self) {
        self.top = 0;
    }

    pub fn scroll_to_bottom(&mut self) {
        self.top = self.max_top();
    }

    /// Searches for `query` (case-insensitive), wrapping round the end like vim.
    /// Starts after the last match while it's on screen, otherwise at the top of the
    /// screen, so `n` after scrolling searches on from what I'm looking at.
    pub fn search(&mut self, query: &str, forward: bool) -> SearchResult {
        let query = query.to_lowercase();
        let n = self.doc.lines.len();
        let (start, skip_start) = match self.marked.filter(|&line| self.on_screen(line)) {
            Some(line) => (line, true),
            None => (self.top_line(), false),
        };
        // After a match, step past it; the last step (k == n) comes back round to it,
        // so a single match is found again, as in vim.
        let steps = if skip_start { 1..=n } else { 0..=n - 1 };
        for k in steps {
            let i = if forward {
                (start + k) % n
            } else {
                (start + n - k) % n
            };
            if self.doc.lines[i].plain().to_lowercase().contains(&query) {
                let wrapped = k == n || if forward { i < start } else { i > start };
                self.jump_to(i);
                return if wrapped {
                    SearchResult::Wrapped
                } else {
                    SearchResult::Found
                };
            }
        }
        SearchResult::NotFound
    }

    /// The first visible row and the total, for the statusline (`help 12/80`).
    pub fn position(&self) -> (usize, usize) {
        let rows = self.rows(self.render_width());
        (self.top + 1, rows.len())
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, theme: &Theme) {
        let width = area.width as usize;
        // What to keep at the top: a pending jump or, after a resize, the line that
        // was at the top (wrapping changes, so the old row number means nothing now).
        let anchor = self
            .jump
            .take()
            .or_else(|| (self.width != 0 && self.width != width).then(|| self.top_line()));
        self.width = width;
        self.height = area.height as usize;
        let rows = self.rows(width);
        if let Some(line) = anchor {
            self.top = first_row_of(&rows, line);
        }
        self.top = self.top.min(rows.len().saturating_sub(self.height.max(1)));
        let visible: Vec<Line> = rows
            .into_iter()
            .skip(self.top)
            .take(self.height)
            .map(|row| row.styled(theme, self.marked))
            .collect();
        Paragraph::new(visible).style(theme.text).render(area, buf);
    }

    fn jump_to(&mut self, line: usize) {
        self.marked = Some(line);
        self.jump = Some(line);
        // Also scroll now, so the position is right before the next frame.
        let rows = self.rows(self.render_width());
        self.top = first_row_of(&rows, line).min(self.max_top());
    }

    /// The logical line shown in the first visible row.
    fn top_line(&self) -> usize {
        let rows = self.rows(self.render_width());
        rows.get(self.top).map_or(0, |row| row.line)
    }

    /// Whether `line` starts inside the visible rows. Before the first frame nothing has
    /// been shown, so everything counts as on screen.
    fn on_screen(&self, line: usize) -> bool {
        if self.height == 0 {
            return true;
        }
        let row = first_row_of(&self.rows(self.render_width()), line);
        (self.top..self.top + self.height).contains(&row)
    }

    fn max_top(&self) -> usize {
        let rows = self.rows(self.render_width()).len();
        rows.saturating_sub(self.height.max(1))
    }

    /// Before the first frame there's no width; lay out as if 72 columns wide.
    fn render_width(&self) -> usize {
        if self.width == 0 { 72 } else { self.width }
    }

    /// Lays the logical lines out as screen rows, wrapping long ones at word breaks.
    fn rows(&self, width: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        for (line_no, line) in self.doc.lines.iter().enumerate() {
            let mut push = |kind, indent: usize, text: String| {
                rows.push(Row {
                    line: line_no,
                    kind,
                    indent,
                    text,
                })
            };
            match line {
                HelpLine::Blank => push(RowKind::Text, 0, String::new()),
                HelpLine::Heading(s) => push(RowKind::Heading, 0, s.clone()),
                HelpLine::Note(s) => {
                    for part in wrap(s, width.saturating_sub(2)) {
                        push(RowKind::Note, 2, part);
                    }
                }
                HelpLine::Text(s) => {
                    for part in wrap(s, width.saturating_sub(2)) {
                        push(RowKind::Text, 2, part);
                    }
                }
                HelpLine::Entry { keys, desc } => {
                    let desc_width = width.saturating_sub(KEY_WIDTH);
                    let parts = wrap(desc, desc_width);
                    if keys.chars().count() + 4 > KEY_WIDTH {
                        // Keys too long for the column: description below.
                        push(RowKind::Keys(keys.clone()), 2, String::new());
                        for part in parts {
                            push(RowKind::Text, KEY_WIDTH, part);
                        }
                    } else {
                        let mut parts = parts.into_iter();
                        let first = parts.next().unwrap_or_default();
                        push(RowKind::Keys(keys.clone()), 2, first);
                        for part in parts {
                            push(RowKind::Text, KEY_WIDTH, part);
                        }
                    }
                }
            }
        }
        rows
    }
}

#[derive(Clone, Debug)]
enum RowKind {
    Heading,
    Note,
    Text,
    /// An entry's first row: keys in the key column, `text` after it.
    Keys(String),
}

/// One screen row of help.
#[derive(Clone, Debug)]
struct Row {
    /// The logical line this row belongs to.
    line: usize,
    kind: RowKind,
    indent: usize,
    text: String,
}

impl Row {
    fn styled(self, theme: &Theme, marked: Option<usize>) -> Line<'static> {
        let pad = " ".repeat(self.indent);
        let mut line = match self.kind {
            RowKind::Heading => Line::from(Span::styled(self.text, theme.heading)),
            RowKind::Note => Line::from(vec![pad.into(), Span::styled(self.text, theme.dim)]),
            RowKind::Text => Line::from(vec![pad.into(), self.text.into()]),
            RowKind::Keys(keys) => {
                let used = self.indent + keys.chars().count();
                let gap = " ".repeat(KEY_WIDTH.saturating_sub(used).max(2));
                Line::from(vec![
                    pad.into(),
                    Span::styled(keys, theme.key),
                    gap.into(),
                    self.text.into(),
                ])
            }
        };
        if marked == Some(self.line) {
            line = line.patch_style(theme.search_match);
        }
        line
    }
}

/// How the leader key reads in help: Space, or the character itself.
fn leader_name(leader: char) -> String {
    if leader == ' ' {
        "Space".into()
    } else {
        leader.to_string()
    }
}

/// The first screen row of logical line `line` (0 if it has none).
fn first_row_of(rows: &[Row], line: usize) -> usize {
    rows.iter().position(|row| row.line == line).unwrap_or(0)
}

/// Greedy word wrap by character count. Help text is plain ASCII plus a few
/// single-width symbols (· ← ↓), so characters and columns agree.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split(' ').flat_map(|w| split_long(w, width)) {
        let needed = if line.is_empty() {
            word.chars().count()
        } else {
            line.chars().count() + 1 + word.chars().count()
        };
        if needed > width && !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    out.push(line);
    out
}

/// A word longer than the line (a long path) in line-sized pieces, so none of it is
/// clipped off the edge.
fn split_long(word: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars.chunks(width).map(|c| c.iter().collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn doc() -> HelpDoc {
        let paths = Paths {
            config_file: PathBuf::from("/home/me/.config/spell-ledger/init.lua"),
            db_file: PathBuf::from("/home/me/.local/share/spell-ledger/ledger.db"),
            history_file: PathBuf::from("/nonexistent/history"),
            lex_file: PathBuf::from("/nonexistent/lex.db"),
            built_lex_file: PathBuf::from("/nonexistent/lex.db"),
            tts_cache: PathBuf::from("/nonexistent/tts"),
        };
        HelpDoc::build(
            &Keymap::default(),
            &Options::default(),
            &Config::default(),
            &paths,
        )
    }

    #[test]
    fn help_lists_every_command_and_option() {
        let text: Vec<String> = doc().lines.iter().map(HelpLine::plain).collect();
        let all = text.join("\n");
        for c in COMMANDS {
            assert!(
                all.contains(&format!(":{}", c.abbreviated())),
                "missing :{}",
                c.name
            );
        }
        for o in OPTIONS {
            assert!(
                all.contains(&format!("{} = ", o.name)),
                "missing {}",
                o.name
            );
        }
    }

    #[test]
    fn every_section_is_a_topic() {
        let d = doc();
        for section in SECTIONS {
            assert!(d.find_topic(section).is_some(), "{section}");
        }
    }

    #[test]
    fn topics_resolve_by_name_and_prefix() {
        let d = doc();
        let about = d.find_topic("about").unwrap();
        assert_eq!(d.lines[about], HelpLine::Heading("About".into()));
        let set = d.find_topic("se").unwrap();
        assert!(d.lines[set].plain().starts_with(":se[t]"));
        assert_eq!(d.find_topic("nonsense"), None);
    }

    #[test]
    fn search_wraps_round() {
        let mut view = HelpView::new(doc());
        // "WordNet" appears once, near the end.
        assert!(matches!(view.search("wordnet", true), SearchResult::Found));
        assert!(matches!(
            view.search("WordNet", true),
            SearchResult::Wrapped
        ));
        // "quit" appears several times; searching on eventually wraps to the first.
        let mut wrapped = false;
        for _ in 0..10 {
            if matches!(view.search("quit", true), SearchResult::Wrapped) {
                wrapped = true;
                break;
            }
        }
        assert!(wrapped);
        assert!(matches!(view.search("zzzz", true), SearchResult::NotFound));
    }

    #[test]
    fn backward_search_goes_up() {
        let mut view = HelpView::new(doc());
        assert!(view.open_topic("about"));
        let about = view.marked.unwrap();
        assert!(matches!(view.search("quit", false), SearchResult::Found));
        assert!(view.marked.unwrap() < about);
    }

    #[test]
    fn wrap_breaks_at_spaces() {
        assert_eq!(wrap("one two three four", 10), ["one two", "three four"]);
        assert_eq!(wrap("", 10), [""]);
        assert_eq!(
            wrap("at /home/me/.local/share", 10),
            ["at", "/home/me/.", "local/shar", "e"]
        );
    }
}
