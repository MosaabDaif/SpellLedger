//! `spell`: Spell Ledger's TUI and command-line interface.

mod cli;
mod config;
mod editor;
mod key;
mod speech;
mod tui;

use std::io::IsTerminal;
use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spell_core::backup;
use spell_core::day::Calendar;
use spell_core::db::Ledger;
use spell_core::lex::{LexError, Lexicon};
use spell_core::paths::{DATA_DIR_VAR, Paths};
use spell_core::seed;
use tui::Start;

/// A terminal companion for writing correct British English.
///
/// Run with no arguments to practise, back where I left off.
#[derive(Parser)]
#[command(name = "spell", version)]
struct Cli {
    /// Start a new practice session instead of going back to where I left off.
    #[arg(long)]
    fresh: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Capture a word I met while reading, with the sentence I found it in.
    ///
    /// `spell add -` reads `word<TAB>sentence<TAB>source` lines from stdin.
    Add {
        /// The word, or `-` to read lines from stdin.
        word: String,
        /// The sentence I found it in.
        #[arg(short = 'c', long = "sentence")]
        sentence: Option<String>,
        /// Where: a book, a site, a person.
        #[arg(short, long)]
        source: Option<String>,
    },
    /// Capture a word and drill it now (Study, then Recall), beyond new_per_day; then
    /// the daily queue.
    ///
    /// With no word: the learning list, for many words at once. `spell learn -` adds
    /// lines from stdin to it (`word | sentence | source`, or TAB-separated).
    Learn {
        /// The word; none for the learning list, `-` to add stdin's lines to it.
        word: Option<String>,
        /// The sentence I found it in.
        #[arg(short = 'c', long = "sentence")]
        sentence: Option<String>,
        /// Where: a book, a site, a person.
        #[arg(short, long)]
        source: Option<String>,
    },
    /// Practise: the daily queue, one pack, or today's captures.
    Practice {
        /// A pack, such as our-re (see `:help` for the list).
        pack: Option<String>,
        /// Today's captures: Study first, then Recall with my own sentence.
        #[arg(long, conflicts_with = "pack")]
        new: bool,
    },
    /// Check text I wrote elsewhere, in the writing editor: `]s` goes to a flag, `z=`
    /// suggests, `zw` logs my mistake, `zg` passes a word, `:w` saves, `:q` quits.
    Check {
        /// The file, or `-` to read stdin.
        file: PathBuf,
    },
    /// Is this spelling right? Opens the app on the answer: a number logs my attempt
    /// against a suggestion, any other key quits.
    Try {
        /// My attempt.
        word: String,
    },
    /// Today's progress and slips in a pane of their own: it follows practice in
    /// another pane as I answer. Tab switches to this week; q quits.
    Today {
        /// Start on this week.
        #[arg(long)]
        week: bool,
    },
    /// Copy the ledger to <path> (VACUUM INTO: a consistent copy, even while spell runs).
    /// Restore by copying it back over ledger.db. The app also keeps a copy a day.
    Backup {
        /// Where to write the copy (it mustn't exist yet).
        path: PathBuf,
    },
    /// The dictionary data (lex.db): where it is, and building it.
    Data {
        #[command(subcommand)]
        command: Option<DataCommand>,
    },
}

#[derive(Subcommand)]
enum DataCommand {
    /// Build lex.db from source files I downloaded (it lists them if any are missing).
    Build {
        /// The directory holding the source files.
        dir: PathBuf,
        /// Where to write lex.db (default: next to the ledger).
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let paths = Paths::from_env().context("could not find your home directory")?;
    match cli.command {
        None if cli.fresh => practise(paths, Start::Daily),
        None => practise(paths, Start::Resume),
        Some(Command::Practice { pack, new }) => {
            let start = match (pack, new) {
                (_, true) => Start::Captures,
                (Some(pack), false) => Start::Pack(pack),
                (None, false) => Start::Daily,
            };
            practise(paths, start)
        }
        Some(Command::Add {
            word,
            sentence,
            source,
        }) => {
            let config = config::load(&paths.config_file);
            let mut ledger = open_ledger(&paths, &config)?;
            let (lexicon, problem) = open_lexicon(&paths);
            if let Some(problem) = problem {
                eprintln!("{problem}");
            }
            if word == "-" {
                cli::add_batch(&mut ledger, lexicon.as_ref(), &config.options)
            } else {
                let capture = spell_core::capture::Capture {
                    word: &word,
                    sentence: sentence.as_deref(),
                    source: source.as_deref(),
                };
                cli::add(&mut ledger, lexicon.as_ref(), &config.options, capture)
            }
        }
        Some(Command::Learn {
            word,
            sentence,
            source,
        }) => {
            // Stdin is read to its end before the app takes the terminal.
            let more = if word.as_deref() == Some("-") {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                    .context("could not read stdin")?;
                Some(text)
            } else {
                None
            };
            // Check first, so a learn without a terminal saves nothing.
            if !std::io::stdout().is_terminal() {
                bail!("spell learn needs a terminal: stdout is not a TTY");
            }
            let word = match (word, more) {
                (_, Some(text)) => return practise(paths, Start::Learning(text)),
                (None, None) => return practise(paths, Start::Learning(String::new())),
                (Some(word), None) => word,
            };
            let config = config::load(&paths.config_file);
            let mut ledger = open_ledger(&paths, &config)?;
            let (lexicon, _) = open_lexicon(&paths);
            let capture = spell_core::capture::Capture {
                word: &word,
                sentence: sentence.as_deref(),
                source: source.as_deref(),
            };
            let (word_id, report) =
                cli::add_one(&mut ledger, lexicon.as_ref(), &config.options, capture)?;
            drop(ledger);
            practise(paths, Start::Learn(word_id, report))
        }
        Some(Command::Check { file }) => {
            // Stdin is read to its end first: the app takes keys from the terminal.
            let (path, text) = if file.as_os_str() == "-" {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                    .context("could not read stdin")?;
                (None, text)
            } else {
                let text = std::fs::read_to_string(&file)
                    .with_context(|| format!("could not read {}", file.display()))?;
                (Some(file), text)
            };
            if !std::io::stdout().is_terminal() {
                bail!("spell check needs a terminal on stdout");
            }
            practise(paths, Start::Check { path, text })
        }
        Some(Command::Try { word }) => practise(paths, Start::Try(word)),
        Some(Command::Today { week }) => {
            if !std::io::stdout().is_terminal() {
                bail!("spell today needs a terminal: stdout is not a TTY");
            }
            let config = config::load(&paths.config_file);
            tui::today::run(&paths.db_file, &config, week, tui::no_color_from_env())
        }
        Some(Command::Backup { path }) => {
            let config = config::load(&paths.config_file);
            let ledger = open_ledger(&paths, &config)?;
            backup::copy_to(ledger.conn(), &path)?;
            println!("backed up the ledger to {}", path.display());
            Ok(())
        }
        Some(Command::Data { command: None }) => cli::data_status(&paths),
        Some(Command::Data {
            command: Some(DataCommand::Build { dir, out }),
        }) => {
            let out = out.unwrap_or(paths.built_lex_file.clone());
            cli::data_build(&dir, &out)?;
            if out != paths.lex_file {
                eprintln!(
                    "note: {DATA_DIR_VAR} is set, so spell reads {}, not this file",
                    paths.lex_file.display()
                );
            }
            Ok(())
        }
    }
}

/// Opens the ledger, and puts the built-in words in it on first run (and again
/// whenever the packs change), with "outline" as the error log's first entry.
fn open_ledger(paths: &Paths, config: &config::Config) -> anyhow::Result<Ledger> {
    let mut ledger = Ledger::open(&paths.db_file)
        .with_context(|| format!("could not open the ledger at {}", paths.db_file.display()))?;
    let calendar = Calendar::new(TimeZone::system(), config.options.day_starts);
    seed::seed(ledger.conn_mut(), Timestamp::now(), &calendar)
        .context("could not put the built-in words in the ledger")?;
    Ok(ledger)
}

/// The dictionary data, if there is any. No `lex.db` at all is normal (it's
/// optional); anything else wrong with it, such as one from an older version, is a
/// problem worth saying.
fn open_lexicon(paths: &Paths) -> (Option<Lexicon>, Option<String>) {
    match Lexicon::open(&paths.lex_file) {
        Ok(lexicon) => (Some(lexicon), None),
        Err(LexError::Missing(_)) => (None, None),
        Err(e) => (None, Some(e.to_string())),
    }
}

/// The first time the app opens each day, a copy of the ledger in `backups/` beside it
/// (the last 7 are kept). What went wrong, if anything, for the command line.
fn daily_backup(paths: &Paths, config: &config::Config, ledger: &Ledger) -> Option<String> {
    let dir = paths.db_file.parent()?.join("backups");
    let today =
        Calendar::new(TimeZone::system(), config.options.day_starts).day_of(Timestamp::now());
    backup::daily(ledger.conn(), &dir, today)
        .err()
        .map(|e| format!("today's backup failed: {e}"))
}

/// The TUI.
fn practise(paths: Paths, start: Start) -> anyhow::Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!("spell needs a terminal: stdout is not a TTY");
    }
    let config = config::load(&paths.config_file);
    let ledger = open_ledger(&paths, &config)?;
    let (lexicon, lex_problem) = open_lexicon(&paths);
    let backup_problem = daily_backup(&paths, &config, &ledger);
    let (options, tts_cache) = (config.options.clone(), paths.tts_cache.clone());
    let mut app = tui::App::new(tui::Setup {
        ledger,
        lexicon,
        lex_problem: lex_problem.or(backup_problem),
        paths,
        config,
        tz: TimeZone::system(),
        no_color: tui::no_color_from_env(),
        start,
        speaker: speech::Speaker::new(&options, tts_cache),
    });
    tui::run(&mut app)?;
    if let Some(line) = app.farewell() {
        println!("{line}");
    }
    Ok(())
}
