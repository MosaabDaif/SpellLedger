//! The `:` command line and the `/` search line: a one-line text field with Tab
//! completion and history, as in vim.
//!
//! Tab completes command names, then whatever the command takes (options, help
//! topics, file paths). It never completes the word in `:add` or `:try`: that would
//! spell it for me. History is per prompt and lasts the session; Up recalls older
//! lines that start with what's typed.

use std::path::{Path, PathBuf};

use spell_core::options::OPTIONS;

use super::commands::{self, COMMANDS, Complete};
use super::help::SECTIONS;
use super::line::LineBuffer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    Command,
    Search,
    /// `gm`: my mnemonic for the word on screen. Enter saves, Esc cancels.
    Mnemonic,
    /// `gs`: my split of a word into syllables.
    Syllables,
    /// `zw`: the right form of the word I'm logging.
    Correction,
}

impl PromptKind {
    /// What the line starts with.
    pub fn lead(self) -> &'static str {
        match self {
            PromptKind::Command => ":",
            PromptKind::Search => "/",
            PromptKind::Mnemonic => "mnemonic: ",
            PromptKind::Syllables => "syllables: ",
            PromptKind::Correction => "correct form: ",
        }
    }
}

pub struct Prompt {
    pub kind: PromptKind,
    pub line: LineBuffer,
    completion: Option<Completion>,
    browsing: Option<Browse>,
}

/// Tab pressed once or more: the candidates, and which one is in the line.
struct Completion {
    /// Where the completed word starts, in characters.
    start: usize,
    /// Where it ends now (after the candidate that was put in).
    end: usize,
    candidates: Vec<String>,
    index: usize,
}

/// Up pressed once or more: what was typed, and which history line is shown.
struct Browse {
    prefix: String,
    /// An index into the history; its length means "back to what I typed".
    index: usize,
}

/// Lines entered, oldest first. Commands are kept between sessions (in the state
/// directory, as vim does); searches last the session.
#[derive(Default)]
pub struct History {
    commands: Vec<String>,
    searches: Vec<String>,
}

/// How many lines each history keeps.
const HISTORY_SIZE: usize = 200;

impl History {
    /// Reads the saved commands. A missing or unreadable file is an empty history:
    /// losing it costs nothing that matters.
    pub fn load(path: &Path) -> History {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut commands: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect();
        let excess = commands.len().saturating_sub(HISTORY_SIZE);
        commands.drain(..excess);
        History {
            commands,
            searches: Vec::new(),
        }
    }

    /// Writes the commands, one per line, creating the directory if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = self.commands.join("\n");
        text.push('\n');
        std::fs::write(path, text)
    }

    pub fn push(&mut self, kind: PromptKind, line: &str) {
        if line.trim().is_empty() {
            return;
        }
        let Some(list) = self.list_mut(kind) else {
            return;
        };
        // Entering a line again moves it to the end instead of keeping two copies.
        list.retain(|l| l != line);
        list.push(line.to_string());
        if list.len() > HISTORY_SIZE {
            list.remove(0);
        }
    }

    fn list(&self, kind: PromptKind) -> &[String] {
        match kind {
            PromptKind::Command => &self.commands,
            PromptKind::Search => &self.searches,
            // Mnemonics are about one word each: no history.
            PromptKind::Mnemonic | PromptKind::Syllables | PromptKind::Correction => &[],
        }
    }

    fn list_mut(&mut self, kind: PromptKind) -> Option<&mut Vec<String>> {
        match kind {
            PromptKind::Command => Some(&mut self.commands),
            PromptKind::Search => Some(&mut self.searches),
            PromptKind::Mnemonic | PromptKind::Syllables | PromptKind::Correction => None,
        }
    }
}

impl Prompt {
    pub fn new(kind: PromptKind) -> Prompt {
        Prompt::with_text(kind, "")
    }

    /// A prompt that starts with `text` in it, the cursor at the end.
    pub fn with_text(kind: PromptKind, text: &str) -> Prompt {
        let mut line = LineBuffer::default();
        line.set(text, usize::MAX);
        Prompt {
            kind,
            line,
            completion: None,
            browsing: None,
        }
    }

    /// Any edit ends a completion or a walk through history.
    pub fn edited(&mut self) {
        self.completion = None;
        self.browsing = None;
    }

    /// Tab (`forward`) and Shift-Tab: put the next or previous candidate in the line.
    pub fn complete(&mut self, forward: bool) {
        self.browsing = None;
        if self.kind != PromptKind::Command {
            return;
        }
        let text: Vec<char> = self.line.text().chars().collect();
        let completion = match self.completion.take() {
            Some(mut c) => {
                let n = c.candidates.len();
                c.index = if forward {
                    (c.index + 1) % n
                } else {
                    (c.index + n - 1) % n
                };
                c
            }
            None => {
                let before: String = self.line.before_cursor();
                let (start, candidates) = candidates(&before);
                if candidates.is_empty() {
                    return;
                }
                let index = if forward { 0 } else { candidates.len() - 1 };
                Completion {
                    start,
                    end: before.chars().count(),
                    candidates,
                    index,
                }
            }
        };
        let candidate = &completion.candidates[completion.index];
        let new: String = text[..completion.start]
            .iter()
            .chain(candidate.chars().collect::<Vec<_>>().iter())
            .chain(text[completion.end.min(text.len())..].iter())
            .collect();
        let end = completion.start + candidate.chars().count();
        self.line.set(&new, end);
        self.completion = Some(Completion { end, ..completion });
    }

    /// Up (`back`) and Down: walk through earlier lines that start with what was typed.
    pub fn history(&mut self, history: &History, back: bool) {
        self.completion = None;
        let list = history.list(self.kind);
        let browse = self.browsing.get_or_insert_with(|| Browse {
            prefix: self.line.text(),
            index: list.len(),
        });
        let matches = |i: &usize| list[*i].starts_with(&browse.prefix);
        let found = if back {
            (0..browse.index).rev().find(matches)
        } else {
            (browse.index + 1..list.len()).find(matches)
        };
        match found {
            Some(i) => {
                browse.index = i;
                let line = list[i].clone();
                self.line.set(&line, usize::MAX);
            }
            // Down past the newest line: back to what I typed.
            None if !back => {
                browse.index = list.len();
                let prefix = browse.prefix.clone();
                self.line.set(&prefix, usize::MAX);
            }
            None => {}
        }
    }
}

/// What Tab can put in place of the word before the cursor: where the word starts,
/// and the candidates in the order Tab cycles through them.
fn candidates(before: &str) -> (usize, Vec<String>) {
    let start = before
        .rfind(' ')
        .map_or(0, |i| before[..=i].chars().count());
    let word: String = before.chars().skip(start).collect();
    if !before.trim_start().contains(' ') {
        let names = COMMANDS
            .iter()
            .map(|c| c.name.to_string())
            .filter(|n| n.starts_with(&word))
            .collect();
        return (start, names);
    }
    let first = before.split_whitespace().next().unwrap_or("");
    let first = first.trim_end_matches('!');
    let Ok(info) = commands::resolve(first) else {
        return (start, Vec::new());
    };
    let words: Vec<String> = match info.complete {
        Complete::Nothing => Vec::new(),
        Complete::Packs => std::iter::once("new".to_string())
            .chain(
                spell_core::packs::library()
                    .packs
                    .into_iter()
                    .map(|p| p.slug),
            )
            .collect(),
        Complete::Options => OPTIONS.iter().map(|o| o.name.to_string()).collect(),
        Complete::HelpTopics => SECTIONS
            .iter()
            .map(|s| s.to_string())
            .chain(COMMANDS.iter().map(|c| c.name.to_string()))
            .chain(OPTIONS.iter().map(|o| o.name.to_string()))
            .collect(),
        Complete::Paths => return (start, paths(&word)),
    };
    let words = words.into_iter().filter(|w| w.starts_with(&word)).collect();
    (start, words)
}

/// File names that complete `word`, a path as typed (`~/` allowed). Directories end
/// in `/`; hidden files only show when the typed name starts with a dot.
fn paths(word: &str) -> Vec<String> {
    let (dir, prefix) = match word.rfind('/') {
        Some(i) => (&word[..=i], &word[i + 1..]),
        None => ("", word),
    };
    let on_disk: PathBuf = match dir.strip_prefix("~/") {
        Some(rest) => match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join(rest),
            None => return Vec::new(),
        },
        None if dir.is_empty() => PathBuf::from("."),
        None => PathBuf::from(dir),
    };
    let Ok(entries) = std::fs::read_dir(&on_disk) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let shown =
                name.starts_with(prefix) && (!name.starts_with('.') || prefix.starts_with('.'));
            let slash = if e.path().is_dir() { "/" } else { "" };
            shown.then(|| format!("{dir}{name}{slash}"))
        })
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(text: &str) -> Prompt {
        let mut p = Prompt::new(PromptKind::Command);
        p.line.set(text, usize::MAX);
        p
    }

    #[test]
    fn tab_completes_command_names_and_cycles() {
        let mut p = prompt("s");
        p.complete(true);
        assert_eq!(p.line.text(), "slips");
        p.complete(true);
        assert_eq!(p.line.text(), "set");
        p.complete(true);
        assert_eq!(p.line.text(), "source");
        p.complete(true);
        assert_eq!(p.line.text(), "slips", "round again");
        p.complete(false);
        assert_eq!(p.line.text(), "source", "Shift-Tab goes back");
    }

    #[test]
    fn tab_completes_options_and_help_topics() {
        let mut p = prompt("set sess");
        p.complete(true);
        assert_eq!(p.line.text(), "set session_size");
        let mut p = prompt("h ab");
        p.complete(true);
        assert_eq!(p.line.text(), "h about");
    }

    #[test]
    fn tab_never_completes_the_word_in_add_or_try() {
        for line in ["add sep", "try sep", "tr sep"] {
            let mut p = prompt(line);
            p.complete(true);
            assert_eq!(p.line.text(), line);
        }
    }

    #[test]
    fn tab_completes_paths() {
        let dir = std::env::temp_dir().join(format!("spell-prompt-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("drafts")).unwrap();
        std::fs::write(dir.join("draft.md"), "").unwrap();
        std::fs::write(dir.join(".hidden"), "").unwrap();
        let base = format!("{}/", dir.display());
        assert_eq!(
            paths(&format!("{base}dra")),
            [format!("{base}draft.md"), format!("{base}drafts/")]
        );
        assert!(paths(&base).iter().all(|p| !p.ends_with(".hidden")));
        assert_eq!(paths(&format!("{base}.h")), [format!("{base}.hidden")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn history_recalls_lines_starting_with_what_is_typed() {
        let mut history = History::default();
        for line in ["set theme=catppuccin", "help about", "set leader=,"] {
            history.push(PromptKind::Command, line);
        }
        let mut p = prompt("set");
        p.history(&history, true);
        assert_eq!(p.line.text(), "set leader=,");
        p.history(&history, true);
        assert_eq!(p.line.text(), "set theme=catppuccin");
        p.history(&history, true);
        assert_eq!(p.line.text(), "set theme=catppuccin", "nothing older");
        p.history(&history, false);
        assert_eq!(p.line.text(), "set leader=,");
        p.history(&history, false);
        assert_eq!(p.line.text(), "set", "back to what I typed");
    }

    #[test]
    fn commands_are_kept_between_sessions_but_searches_are_not() {
        let dir = std::env::temp_dir().join(format!("spell-history-{}", std::process::id()));
        let path = dir.join("state").join("history");
        let mut history = History::default();
        for i in 0..250 {
            history.push(PromptKind::Command, &format!("help {i}"));
        }
        history.push(PromptKind::Search, "retention");
        history.save(&path).unwrap();
        let loaded = History::load(&path);
        assert_eq!(
            loaded.list(PromptKind::Command).len(),
            200,
            "the newest 200"
        );
        assert_eq!(loaded.list(PromptKind::Command)[0], "help 50");
        assert!(loaded.list(PromptKind::Search).is_empty());
        assert!(
            History::load(&dir.join("missing"))
                .list(PromptKind::Command)
                .is_empty()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn history_keeps_one_copy_and_ignores_blank_lines() {
        let mut history = History::default();
        history.push(PromptKind::Command, "help");
        history.push(PromptKind::Command, "set");
        history.push(PromptKind::Command, "help");
        history.push(PromptKind::Command, "  ");
        assert_eq!(history.list(PromptKind::Command), ["set", "help"]);
        assert!(
            history.list(PromptKind::Search).is_empty(),
            "searches are separate"
        );
    }
}
