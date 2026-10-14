//! The `:` command table and parser. `:help` lists this table, so adding a command
//! here documents it.
//!
//! Abbreviations are fixed and vim-style: `se[t]` accepts `se`, `set` and nothing
//! shorter, so `:s` is ambiguous for good instead of changing meaning when a later
//! milestone adds a command. An exact name always wins. Every command in the spec is
//! here from M1 on; the ones not built yet say which milestone brings them.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Practice,
    Add,
    Learn,
    Learning,
    Test,
    Try,
    Words,
    Today,
    Slips,
    Draft,
    Edit,
    Write,
    WriteQuit,
    Exit,
    Check,
    Plan,
    Listen,
    Export,
    Import,
    Set,
    Source,
    Help,
    Quit,
    /// Debug builds only: panics, to try the terminal restore by hand.
    #[cfg(debug_assertions)]
    Panic,
}

/// What Tab completes in a command's arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Complete {
    /// Nothing. `:add` and `:try` take a word, and completing it would spell it for me.
    Nothing,
    Options,
    HelpTopics,
    Packs,
    Paths,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: &'static str,
    /// The shortest accepted abbreviation, in characters: 2 for `se[t]`.
    pub min: usize,
    pub args: &'static str,
    pub summary: &'static str,
    /// Whether `!` is allowed after the name (`:q!`).
    pub bang: bool,
    pub command: Command,
    /// The milestone that builds it, while it isn't built yet.
    pub arrives: Option<&'static str>,
    pub complete: Complete,
}

impl CommandInfo {
    /// The name as vim writes it, with the optional part in brackets: `se[t]`.
    pub fn abbreviated(&self) -> String {
        if self.min >= self.name.len() {
            self.name.to_string()
        } else {
            format!("{}[{}]", &self.name[..self.min], &self.name[self.min..])
        }
    }
}

const fn cmd(
    name: &'static str,
    min: usize,
    args: &'static str,
    summary: &'static str,
    command: Command,
    arrives: Option<&'static str>,
    complete: Complete,
) -> CommandInfo {
    CommandInfo {
        name,
        min,
        args,
        summary,
        bang: false,
        command,
        arrives,
        complete,
    }
}

/// The same, for commands that take `!`.
const fn cmd_bang(
    name: &'static str,
    min: usize,
    args: &'static str,
    summary: &'static str,
    command: Command,
) -> CommandInfo {
    CommandInfo {
        name,
        min,
        args,
        summary,
        bang: true,
        command,
        arrives: None,
        complete: Complete::Nothing,
    }
}

/// Every command, in the order `:help` lists them.
pub const COMMANDS: &[CommandInfo] = &[
    cmd(
        "practice",
        2,
        "[pack|new]",
        "practise: the daily queue, one pack (Tab lists them), or new: today's captures",
        Command::Practice,
        None,
        Complete::Packs,
    ),
    cmd(
        "add",
        1,
        "<word> [| sentence [| source]]",
        "capture a word, with the sentence I found it in",
        Command::Add,
        None,
        Complete::Nothing,
    ),
    cmd(
        "learn",
        3,
        "[word [| sentence [| source]]]",
        "capture a word and drill it now, beyond new_per_day; no word: the learning list",
        Command::Learn,
        None,
        Complete::Nothing,
    ),
    cmd(
        "learning",
        6,
        "",
        "the learning list: many words at once, each checked; :learn learns them",
        Command::Learning,
        None,
        Complete::Nothing,
    ),
    cmd(
        "test",
        2,
        "",
        "the fixed 100-word test",
        Command::Test,
        Some("M6"),
        Complete::Nothing,
    ),
    cmd(
        "try",
        2,
        "<word>",
        "is this spelling right?",
        Command::Try,
        None,
        Complete::Nothing,
    ),
    cmd(
        "words",
        2,
        "",
        "the list of my words",
        Command::Words,
        None,
        Complete::Nothing,
    ),
    cmd(
        "today",
        2,
        "",
        "my progress and slips today (Tab: this week)",
        Command::Today,
        None,
        Complete::Nothing,
    ),
    cmd(
        "slips",
        2,
        "",
        "what I keep getting wrong, and what I've fixed",
        Command::Slips,
        Some("M5"),
        Complete::Nothing,
    ),
    cmd(
        "draft",
        2,
        "[15m] [200w]",
        "write freely, then check it",
        Command::Draft,
        None,
        Complete::Nothing,
    ),
    CommandInfo {
        args: "<file>",
        complete: Complete::Paths,
        ..cmd_bang(
            "edit",
            1,
            "",
            "open a file in the writing editor, checked (:e! drops unsaved changes)",
            Command::Edit,
        )
    },
    CommandInfo {
        args: "[path]",
        complete: Complete::Paths,
        ..cmd_bang(
            "write",
            1,
            "",
            "save the draft or file being edited",
            Command::Write,
        )
    },
    cmd_bang("wq", 2, "", "save, then close", Command::WriteQuit),
    cmd_bang("xit", 1, "", "save if changed, then close", Command::Exit),
    cmd(
        "check",
        1,
        "",
        "run the check pass on the text being edited",
        Command::Check,
        None,
        Complete::Nothing,
    ),
    cmd(
        "plan",
        2,
        "[start|stop]",
        "the optional 14-day plan",
        Command::Plan,
        Some("M6"),
        Complete::Nothing,
    ),
    cmd(
        "listen",
        2,
        "[file]",
        "dictation: hear a sentence, type it",
        Command::Listen,
        Some("M7"),
        Complete::Paths,
    ),
    cmd(
        "export",
        3,
        "csv <path>",
        "export my words as CSV",
        Command::Export,
        Some("M6"),
        Complete::Paths,
    ),
    cmd(
        "import",
        3,
        "csv <path>",
        "import words from CSV",
        Command::Import,
        Some("M6"),
        Complete::Paths,
    ),
    cmd(
        "set",
        2,
        "{option}={value} | {option}?",
        "change or show an option for this session",
        Command::Set,
        None,
        Complete::Options,
    ),
    cmd(
        "source",
        2,
        "",
        "reload init.lua",
        Command::Source,
        None,
        Complete::Nothing,
    ),
    cmd(
        "help",
        1,
        "[topic]",
        "this help; topics: start, commands, keys, options, config, about",
        Command::Help,
        None,
        Complete::HelpTopics,
    ),
    cmd_bang(
        "quit",
        1,
        "",
        "quit (:q, :q!); every answer is already saved",
        Command::Quit,
    ),
];

/// A parsed command line.
#[derive(Debug, PartialEq, Eq)]
pub struct Parsed<'a> {
    pub info: &'static CommandInfo,
    pub bang: bool,
    /// Everything after the name, trimmed.
    pub args: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Unknown(String),
    /// Too short to be any one command: the commands it could start.
    Ambiguous(String, Vec<&'static CommandInfo>),
    NoBang(&'static str),
    NoArgs(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Unknown(name) => write!(f, "unknown command: {name}"),
            ParseError::Ambiguous(name, matches) => {
                let names: Vec<String> = matches.iter().map(|c| c.abbreviated()).collect();
                write!(f, "ambiguous command: {name} ({})", names.join(", "))
            }
            ParseError::NoBang(name) => write!(f, ":{name} doesn't take !"),
            ParseError::NoArgs(name) => write!(f, ":{name} doesn't take arguments"),
        }
    }
}

/// Finds the command `name` stands for: an exact name, or an abbreviation at least
/// as long as the command's minimum.
pub fn resolve(name: &str) -> Result<&'static CommandInfo, ParseError> {
    if let Some(exact) = COMMANDS.iter().find(|c| c.name == name) {
        return Ok(exact);
    }
    if let Some(abbrev) = COMMANDS
        .iter()
        .find(|c| name.len() >= c.min && c.name.starts_with(name))
    {
        return Ok(abbrev);
    }
    let starts: Vec<&'static CommandInfo> = if name.is_empty() {
        Vec::new()
    } else {
        COMMANDS
            .iter()
            .filter(|c| c.name.starts_with(name))
            .collect()
    };
    if starts.is_empty() {
        Err(ParseError::Unknown(name.to_string()))
    } else {
        Err(ParseError::Ambiguous(name.to_string(), starts))
    }
}

/// Parses a command line (without the leading `:`). An empty line is `Ok(None)`.
pub fn parse(line: &str) -> Result<Option<Parsed<'_>>, ParseError> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    // Hidden: not in the table, so no abbreviation reaches it and `:help` doesn't
    // list it.
    #[cfg(debug_assertions)]
    if line == "panic" {
        return Ok(Some(Parsed {
            info: &PANIC,
            bang: false,
            args: "",
        }));
    }
    // The name is the leading run of letters, as in vim: `:q!`, `:set x=1`.
    let name_end = line
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(line.len());
    let (name, rest) = line.split_at(name_end);
    if name.is_empty() {
        let word = line.split_whitespace().next().unwrap_or(line);
        return Err(ParseError::Unknown(word.to_string()));
    }
    let info = resolve(name)?;
    let (bang, args) = match rest.strip_prefix('!') {
        Some(after) => (true, after),
        None => (false, rest),
    };
    if bang && !info.bang {
        return Err(ParseError::NoBang(info.name));
    }
    // `:helpx` is an unknown command, not `:help x`.
    if !args.is_empty() && !args.starts_with(char::is_whitespace) {
        return Err(ParseError::Unknown(line.to_string()));
    }
    let args = args.trim();
    if info.args.is_empty() && !args.is_empty() {
        return Err(ParseError::NoArgs(info.name));
    }
    Ok(Some(Parsed { info, bang, args }))
}

#[cfg(debug_assertions)]
static PANIC: CommandInfo = cmd("panic", 5, "", "", Command::Panic, None, Complete::Nothing);

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> Command {
        parse(line).unwrap().unwrap().info.command
    }

    #[test]
    fn exact_names_and_fixed_abbreviations() {
        assert_eq!(ok("help"), Command::Help);
        assert_eq!(ok("h"), Command::Help);
        assert_eq!(ok("q"), Command::Quit);
        assert_eq!(ok("se"), Command::Set);
        assert_eq!(ok("so"), Command::Source);
        assert_eq!(ok("pr"), Command::Practice);
        assert_eq!(ok("pl"), Command::Plan);
        assert_eq!(ok("dr"), Command::Draft);
        assert_eq!(ok("e"), Command::Edit);
        assert_eq!(ok("exp"), Command::Export);
    }

    #[test]
    fn w_and_write_always_save() {
        for line in ["w", "wr", "wri", "write"] {
            assert_eq!(ok(line), Command::Write, ":{line}");
        }
        assert_eq!(ok("wq"), Command::WriteQuit);
        assert_eq!(ok("x"), Command::Exit);
        assert_eq!(ok("wo"), Command::Words);
    }

    #[test]
    fn too_short_is_ambiguous_for_good() {
        assert_eq!(
            parse("s").unwrap_err().to_string(),
            "ambiguous command: s (sl[ips], se[t], so[urce])"
        );
        assert_eq!(
            parse("ex").unwrap_err().to_string(),
            "ambiguous command: ex (exp[ort])",
            "export needs exp"
        );
        assert_eq!(
            parse("p").unwrap_err().to_string(),
            "ambiguous command: p (pr[actice], pl[an])"
        );
    }

    #[test]
    fn every_abbreviation_is_unambiguous() {
        for info in COMMANDS {
            for len in info.min..=info.name.len() {
                let short = &info.name[..len];
                assert_eq!(
                    resolve(short).unwrap().command,
                    info.command,
                    ":{short} should be :{}",
                    info.name
                );
            }
        }
    }

    #[test]
    fn unknown_commands() {
        assert_eq!(
            parse("foo").unwrap_err().to_string(),
            "unknown command: foo"
        );
        assert_eq!(parse("3").unwrap_err(), ParseError::Unknown("3".into()));
        assert_eq!(
            parse("helpx").unwrap_err(),
            ParseError::Unknown("helpx".into())
        );
    }

    #[test]
    fn bang_and_arguments() {
        let quit = parse("q!").unwrap().unwrap();
        assert_eq!((quit.info.command, quit.bang), (Command::Quit, true));
        assert_eq!(parse("set!"), Err(ParseError::NoBang("set")));
        let set = parse("  set  session_size=30  ").unwrap().unwrap();
        assert_eq!(set.args, "session_size=30");
        assert_eq!(parse("source other.lua"), Err(ParseError::NoArgs("source")));
        assert_eq!(parse("q now"), Err(ParseError::NoArgs("quit")));
    }

    #[test]
    fn empty_line_does_nothing() {
        assert_eq!(parse("   "), Ok(None));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn panic_is_hidden_and_exact() {
        assert_eq!(ok("panic"), Command::Panic);
        assert!(parse("pan").is_err());
        assert!(COMMANDS.iter().all(|c| c.name != "panic"));
    }

    #[test]
    fn abbreviated_names() {
        assert_eq!(resolve("set").unwrap().abbreviated(), "se[t]");
        assert_eq!(resolve("wq").unwrap().abbreviated(), "wq");
    }
}
