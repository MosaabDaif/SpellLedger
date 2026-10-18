//! Every user option: its name, default and validation.
//!
//! `init.lua` (`s.opt.name = value`) and `:set name=value` both end up in [`Options::set`],
//! so an option is validated the same way wherever it comes from. `:help` lists [`OPTIONS`].

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    /// The terminal's own 16 ANSI colours.
    Terminal,
    /// Catppuccin Mocha, in true colour.
    Catppuccin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    /// -ise everywhere: organise, realise.
    Ise,
    /// Oxford spelling: accepts -ize (organize) but still requires -yse (analyse).
    Oxford,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub theme: Theme,
    /// The key that starts `<leader>` mappings. One character.
    pub leader: char,
    pub session_size: u32,
    /// New words per day outside a plan. A running plan raises it to 15.
    pub new_per_day: u32,
    /// The learning list drills this many of its words at once; the rest wait.
    pub learn_now: u32,
    /// FSRS desired retention.
    pub retention: f64,
    pub spelling: Spelling,
    /// Card stability (days) after which a card may be shown in Listen mode.
    pub listen_after_days: u32,
    /// Text-to-speech engines, tried in order.
    pub tts: Vec<String>,
    /// Piper's voice: the path to an en_GB `.onnx` model. Piper is used only when set.
    pub piper_voice: String,
    /// How long to wait for the next key of a mapping, in milliseconds.
    pub timeoutlen: u32,
    /// The local hour (0 to 23) at which a new day starts.
    pub day_starts: u8,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            theme: Theme::Terminal,
            leader: ' ',
            session_size: 20,
            new_per_day: 20,
            learn_now: 10,
            retention: 0.90,
            spelling: Spelling::Ise,
            listen_after_days: 21,
            tts: vec!["piper".into(), "espeak-ng".into()],
            piper_voice: String::new(),
            timeoutlen: 1000,
            day_starts: crate::day::DEFAULT_DAY_STARTS,
        }
    }
}

/// A value as it arrives from Lua or from the `:set` command line.
#[derive(Clone, Debug, PartialEq)]
pub enum OptValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<String>),
}

impl fmt::Display for OptValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OptValue::Bool(b) => write!(f, "{b}"),
            OptValue::Int(n) => write!(f, "{n}"),
            OptValue::Float(x) => write!(f, "{x}"),
            OptValue::Str(s) => write!(f, "{s:?}"),
            OptValue::List(items) => write!(f, "{{{}}}", items.join(", ")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OptionError {
    #[error("unknown option: {0}")]
    Unknown(String),
    #[error("invalid value for {name}: {value} (expected {expected})")]
    Invalid {
        name: &'static str,
        value: String,
        expected: &'static str,
    },
}

/// The kind of value an option takes. Used to parse `:set` input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Float,
    Str,
    List,
}

pub struct OptionInfo {
    pub name: &'static str,
    pub kind: Kind,
    /// Allowed values, shown in `:help` and in error messages.
    pub expected: &'static str,
    pub summary: &'static str,
}

/// Every option, in the order `:help` shows them.
pub const OPTIONS: &[OptionInfo] = &[
    OptionInfo {
        name: "theme",
        kind: Kind::Str,
        expected: "\"terminal\" or \"catppuccin\"",
        summary: "colours: the terminal's own, or Catppuccin Mocha",
    },
    OptionInfo {
        name: "leader",
        kind: Kind::Str,
        expected: "one character, or <Space>",
        summary: "the key that starts <leader> mappings",
    },
    OptionInfo {
        name: "session_size",
        kind: Kind::Int,
        expected: "a whole number from 1 to 200",
        summary: "cards per session before the summary",
    },
    OptionInfo {
        name: "new_per_day",
        kind: Kind::Int,
        expected: "a whole number from 0 to 100",
        summary: "new words per day (at least 15 while a plan runs)",
    },
    OptionInfo {
        name: "learn_now",
        kind: Kind::Int,
        expected: "a whole number from 1 to 50",
        summary: "words the learning list drills at once; the rest wait for the coming days",
    },
    OptionInfo {
        name: "retention",
        kind: Kind::Float,
        expected: "a number from 0.70 to 0.99",
        summary: "FSRS desired retention",
    },
    OptionInfo {
        name: "spelling",
        kind: Kind::Str,
        expected: "\"ise\" or \"oxford\"",
        summary: "ise: organise; oxford: organize, but still analyse",
    },
    OptionInfo {
        name: "listen_after_days",
        kind: Kind::Int,
        expected: "a whole number from 1 to 3650",
        summary: "stability (days) before a card can be a Listen card",
    },
    OptionInfo {
        name: "tts",
        kind: Kind::List,
        expected: "a list of \"piper\" and \"espeak-ng\"",
        summary: "text-to-speech engines, tried in order",
    },
    OptionInfo {
        name: "piper_voice",
        kind: Kind::Str,
        expected: "the path to an en_GB .onnx voice, or \"\"",
        summary: "Piper's voice; Piper is used only when this is set and piper is installed",
    },
    OptionInfo {
        name: "timeoutlen",
        kind: Kind::Int,
        expected: "milliseconds from 0 to 10000",
        summary: "how long to wait for the next key of a mapping",
    },
    OptionInfo {
        name: "day_starts",
        kind: Kind::Int,
        expected: "an hour from 0 to 23",
        summary: "the hour a new day starts, so a late session counts for the evening",
    },
];

pub fn info(name: &str) -> Option<&'static OptionInfo> {
    OPTIONS.iter().find(|o| o.name == name)
}

impl Options {
    /// Sets one option. On error the option keeps its previous value.
    pub fn set(&mut self, name: &str, value: OptValue) -> Result<(), OptionError> {
        let info = info(name).ok_or_else(|| OptionError::Unknown(name.to_string()))?;
        let invalid = || OptionError::Invalid {
            name: info.name,
            value: value.to_string(),
            expected: info.expected,
        };
        match info.name {
            "theme" => {
                self.theme = match as_str(&value) {
                    Some("terminal") => Theme::Terminal,
                    Some("catppuccin") => Theme::Catppuccin,
                    _ => return Err(invalid()),
                }
            }
            "leader" => {
                let s = as_str(&value).ok_or_else(invalid)?;
                // `<Space>` is how `:set leader?` shows it, so it must be accepted back.
                let s = if s.eq_ignore_ascii_case("<space>") {
                    " "
                } else {
                    s
                };
                let mut chars = s.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => self.leader = c,
                    _ => return Err(invalid()),
                }
            }
            "session_size" => self.session_size = int_in(&value, 1, 200).ok_or_else(invalid)?,
            "new_per_day" => self.new_per_day = int_in(&value, 0, 100).ok_or_else(invalid)?,
            "learn_now" => self.learn_now = int_in(&value, 1, 50).ok_or_else(invalid)?,
            "retention" => {
                let x = match value {
                    OptValue::Float(x) => x,
                    OptValue::Int(n) => n as f64,
                    _ => return Err(invalid()),
                };
                if !(0.70..=0.99).contains(&x) {
                    return Err(invalid());
                }
                self.retention = x;
            }
            "spelling" => {
                self.spelling = match as_str(&value) {
                    Some("ise") => Spelling::Ise,
                    Some("oxford") => Spelling::Oxford,
                    _ => return Err(invalid()),
                }
            }
            "listen_after_days" => {
                self.listen_after_days = int_in(&value, 1, 3650).ok_or_else(invalid)?
            }
            "tts" => {
                let list = match &value {
                    OptValue::List(items) => items.clone(),
                    // A single engine is fine too: tts = "espeak-ng".
                    OptValue::Str(s) => vec![s.clone()],
                    _ => return Err(invalid()),
                };
                if !list.iter().all(|e| e == "piper" || e == "espeak-ng") {
                    return Err(invalid());
                }
                self.tts = list;
            }
            "piper_voice" => self.piper_voice = as_str(&value).ok_or_else(invalid)?.to_string(),
            "timeoutlen" => self.timeoutlen = int_in(&value, 0, 10_000).ok_or_else(invalid)?,
            "day_starts" => self.day_starts = int_in(&value, 0, 23).ok_or_else(invalid)? as u8,
            _ => unreachable!("every OPTIONS entry has a match arm"),
        }
        Ok(())
    }

    /// Parses the text after `name=` in `:set name=value` and sets the option.
    pub fn set_from_str(&mut self, name: &str, raw: &str) -> Result<(), OptionError> {
        let info = info(name).ok_or_else(|| OptionError::Unknown(name.to_string()))?;
        let raw = raw.trim();
        let value = match info.kind {
            Kind::Int => raw
                .parse()
                .map(OptValue::Int)
                .unwrap_or_else(|_| OptValue::Str(raw.into())),
            Kind::Float => raw
                .parse()
                .map(OptValue::Float)
                .unwrap_or_else(|_| OptValue::Str(raw.into())),
            Kind::Str => OptValue::Str(raw.into()),
            Kind::List => OptValue::List(
                raw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            ),
        };
        self.set(name, value)
    }

    /// The current value as `:set name?` shows it.
    pub fn get(&self, name: &str) -> Option<String> {
        let text = match info(name)?.name {
            "theme" => match self.theme {
                Theme::Terminal => "terminal".into(),
                Theme::Catppuccin => "catppuccin".into(),
            },
            "leader" if self.leader == ' ' => "<Space>".into(),
            "leader" => self.leader.to_string(),
            "session_size" => self.session_size.to_string(),
            "new_per_day" => self.new_per_day.to_string(),
            "learn_now" => self.learn_now.to_string(),
            "retention" => format!("{:.2}", self.retention),
            "spelling" => match self.spelling {
                Spelling::Ise => "ise".into(),
                Spelling::Oxford => "oxford".into(),
            },
            "listen_after_days" => self.listen_after_days.to_string(),
            "tts" => self.tts.join(","),
            "piper_voice" => self.piper_voice.clone(),
            "timeoutlen" => self.timeoutlen.to_string(),
            "day_starts" => self.day_starts.to_string(),
            _ => unreachable!("every OPTIONS entry has a match arm"),
        };
        Some(text)
    }
}

fn as_str(value: &OptValue) -> Option<&str> {
    match value {
        OptValue::Str(s) => Some(s),
        _ => None,
    }
}

/// An integer in `lo..=hi`. Lua numbers like `20.0` count as integers.
fn int_in(value: &OptValue, lo: u32, hi: u32) -> Option<u32> {
    let n = match *value {
        OptValue::Int(n) => n,
        OptValue::Float(x) if x.fract() == 0.0 && x.abs() < 1e12 => x as i64,
        _ => return None,
    };
    u32::try_from(n).ok().filter(|n| (lo..=hi).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_spec() {
        let o = Options::default();
        assert_eq!(o.theme, Theme::Terminal);
        assert_eq!(o.leader, ' ');
        assert_eq!(o.session_size, 20);
        assert_eq!(o.new_per_day, 20);
        assert_eq!(o.retention, 0.90);
        assert_eq!(o.spelling, Spelling::Ise);
        assert_eq!(o.listen_after_days, 21);
        assert_eq!(o.tts, ["piper", "espeak-ng"]);
        assert_eq!(o.timeoutlen, 1000);
        assert_eq!(o.day_starts, 4);
    }

    #[test]
    fn every_option_has_a_getter() {
        let o = Options::default();
        for info in OPTIONS {
            assert!(o.get(info.name).is_some(), "{}", info.name);
        }
    }

    #[test]
    fn valid_values_are_applied() {
        let mut o = Options::default();
        o.set("theme", OptValue::Str("catppuccin".into())).unwrap();
        o.set("leader", OptValue::Str(",".into())).unwrap();
        o.set("session_size", OptValue::Int(30)).unwrap();
        o.set("new_per_day", OptValue::Float(12.0)).unwrap();
        o.set("retention", OptValue::Float(0.85)).unwrap();
        o.set("spelling", OptValue::Str("oxford".into())).unwrap();
        o.set("tts", OptValue::Str("espeak-ng".into())).unwrap();
        assert_eq!(o.theme, Theme::Catppuccin);
        assert_eq!(o.leader, ',');
        assert_eq!(o.session_size, 30);
        assert_eq!(o.new_per_day, 12);
        assert_eq!(o.retention, 0.85);
        assert_eq!(o.spelling, Spelling::Oxford);
        assert_eq!(o.tts, ["espeak-ng"]);
    }

    #[test]
    fn invalid_values_keep_the_previous_value() {
        let mut o = Options::default();
        let cases = [
            ("theme", OptValue::Str("solarized".into())),
            ("leader", OptValue::Str("ab".into())),
            ("leader", OptValue::Str(String::new())),
            ("session_size", OptValue::Int(0)),
            ("session_size", OptValue::Float(20.5)),
            ("new_per_day", OptValue::Int(-1)),
            ("retention", OptValue::Float(0.5)),
            ("retention", OptValue::Str("high".into())),
            ("spelling", OptValue::Str("ize".into())),
            ("tts", OptValue::List(vec!["say".into()])),
            ("timeoutlen", OptValue::Bool(true)),
            ("day_starts", OptValue::Int(24)),
        ];
        for (name, value) in cases {
            let err = o.set(name, value.clone()).unwrap_err();
            assert!(
                matches!(err, OptionError::Invalid { .. }),
                "{name} = {value}"
            );
        }
        assert_eq!(o, Options::default());
    }

    #[test]
    fn unknown_options_are_reported() {
        let mut o = Options::default();
        assert_eq!(
            o.set("sesion_size", OptValue::Int(3)),
            Err(OptionError::Unknown("sesion_size".into()))
        );
    }

    #[test]
    fn set_from_str_parses_by_kind() {
        let mut o = Options::default();
        o.set_from_str("session_size", "25").unwrap();
        o.set_from_str("retention", "0.92").unwrap();
        o.set_from_str("tts", "espeak-ng, piper").unwrap();
        o.set_from_str("theme", "catppuccin").unwrap();
        o.set_from_str("leader", ",").unwrap();
        assert_eq!(o.leader, ',');
        o.set_from_str("leader", "<Space>").unwrap();
        assert_eq!(o.session_size, 25);
        assert_eq!(o.retention, 0.92);
        assert_eq!(o.tts, ["espeak-ng", "piper"]);
        assert_eq!(o.theme, Theme::Catppuccin);
        assert_eq!(o.leader, ' ');
        assert!(o.set_from_str("session_size", "lots").is_err());
    }

    #[test]
    fn errors_read_well() {
        let mut o = Options::default();
        let err = o.set_from_str("retention", "2").unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid value for retention: 2 (expected a number from 0.70 to 0.99)"
        );
    }
}
