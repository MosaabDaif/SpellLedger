//! The `:` command table and parser. `:help` lists this table, so adding a command
//! here documents it.
//!
//! Commands accept any unique prefix (`:h` is `:help`); an exact name always wins.
//! M1 adds Tab completion and history on top of this table.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Quit,
    Set,
    Source,
    /// Debug builds only: panics, to try the terminal restore by hand.
    #[cfg(debug_assertions)]
    Panic,
}

pub struct CommandInfo {
    pub name: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
    /// Whether `!` is allowed after the name (`:q!`).
    pub bang: bool,
    pub command: Command,
}

/// Every command, in the order `:help` lists them.
pub const COMMANDS: &[CommandInfo] = &[
    CommandInfo {
        name: "help",
        args: "[topic]",
        summary: "this help; topics: start, commands, keys, options, about",
        bang: false,
        command: Command::Help,
    },
    CommandInfo {
        name: "quit",
        args: "",
        summary: "quit (:q, :q!); every answer is already saved",
        bang: true,
        command: Command::Quit,
    },
    CommandInfo {
        name: "set",
        args: "{option}={value} | {option}?",
        summary: "change or show an option for this session",
        bang: false,
        command: Command::Set,
    },
    CommandInfo {
        name: "source",
        args: "",
        summary: "reload init.lua",
        bang: false,
        command: Command::Source,
    },
];

/// A parsed command line. `!` is validated but not passed on yet: nothing needs
/// `:q` and `:q!` to differ until the writing editor can have unsaved changes (M4).
#[derive(Debug, PartialEq, Eq)]
pub struct Parsed<'a> {
    pub command: Command,
    /// Everything after the name, trimmed.
    pub args: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Unknown(String),
    Ambiguous(String, Vec<&'static str>),
    NoBang(&'static str),
    NoArgs(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Unknown(name) => write!(f, "unknown command: {name}"),
            ParseError::Ambiguous(name, matches) => {
                write!(f, "ambiguous command: {name} ({})", matches.join(", "))
            }
            ParseError::NoBang(name) => write!(f, ":{name} doesn't take !"),
            ParseError::NoArgs(name) => write!(f, ":{name} doesn't take arguments"),
        }
    }
}

/// Finds the command named `name`, by exact name or unique prefix.
pub fn resolve(name: &str) -> Result<&'static CommandInfo, ParseError> {
    if let Some(exact) = COMMANDS.iter().find(|c| c.name == name) {
        return Ok(exact);
    }
    let matches: Vec<&CommandInfo> = if name.is_empty() {
        Vec::new()
    } else {
        COMMANDS
            .iter()
            .filter(|c| c.name.starts_with(name))
            .collect()
    };
    match matches.as_slice() {
        [one] => Ok(one),
        [] => Err(ParseError::Unknown(name.to_string())),
        many => Err(ParseError::Ambiguous(
            name.to_string(),
            many.iter().map(|c| c.name).collect(),
        )),
    }
}

/// Parses a command line (without the leading `:`). An empty line is `Ok(None)`.
pub fn parse(line: &str) -> Result<Option<Parsed<'_>>, ParseError> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    // Hidden: not in the table, so no prefix reaches it and `:help` doesn't list it.
    #[cfg(debug_assertions)]
    if line == "panic" {
        return Ok(Some(Parsed {
            command: Command::Panic,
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
    Ok(Some(Parsed {
        command: info.command,
        args,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> Parsed<'_> {
        parse(line).unwrap().unwrap()
    }

    #[test]
    fn exact_names_and_unique_prefixes() {
        assert_eq!(ok("help").command, Command::Help);
        assert_eq!(ok("h").command, Command::Help);
        assert_eq!(ok("q").command, Command::Quit);
        assert_eq!(ok("so").command, Command::Source);
        assert_eq!(ok("se").command, Command::Set);
    }

    #[test]
    fn ambiguous_prefixes_list_the_candidates() {
        assert_eq!(
            parse("s"),
            Err(ParseError::Ambiguous("s".into(), vec!["set", "source"]))
        );
        assert_eq!(
            parse("s").unwrap_err().to_string(),
            "ambiguous command: s (set, source)"
        );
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
        assert_eq!(ok("q!").command, Command::Quit);
        assert_eq!(parse("set!"), Err(ParseError::NoBang("set")));
        let set = ok("  set  session_size=30  ");
        assert_eq!(set.args, "session_size=30");
        assert_eq!(ok("help about").args, "about");
        assert_eq!(parse("source other.lua"), Err(ParseError::NoArgs("source")));
        assert_eq!(parse("q now"), Err(ParseError::NoArgs("quit")));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn panic_is_hidden_and_exact() {
        assert_eq!(ok("panic").command, Command::Panic);
        assert!(parse("pan").is_err());
        assert!(COMMANDS.iter().all(|c| c.name != "panic"));
    }

    #[test]
    fn empty_line_does_nothing() {
        assert_eq!(parse("   "), Ok(None));
    }

    #[test]
    fn every_command_resolves_by_its_own_name() {
        for info in COMMANDS {
            assert_eq!(resolve(info.name).unwrap().command, info.command);
        }
    }
}
