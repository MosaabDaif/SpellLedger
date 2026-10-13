//! `spell`: Spell Ledger's TUI and command-line interface.

mod config;
mod editor;
mod key;
mod tui;

use std::io::IsTerminal;

use anyhow::{Context, bail};
use clap::Parser;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use spell_core::day::Calendar;
use spell_core::db::Ledger;
use spell_core::paths::Paths;
use spell_core::seed;

/// A terminal companion for writing correct British English.
///
/// Run with no arguments to practise.
#[derive(Parser)]
#[command(name = "spell", version)]
struct Cli {}

fn main() -> anyhow::Result<()> {
    Cli::parse();

    if !std::io::stdout().is_terminal() {
        bail!("spell needs a terminal: stdout is not a TTY");
    }
    let paths = Paths::from_env().context("could not find your home directory")?;
    let mut ledger = Ledger::open(&paths.db_file)
        .with_context(|| format!("could not open the ledger at {}", paths.db_file.display()))?;
    let config = config::load(&paths.config_file);
    let tz = TimeZone::system();
    // The built-in words, and "outline" as the error log's first entry, on first run
    // (and the built-in words again whenever the packs change).
    let calendar = Calendar::new(tz.clone(), config.options.day_starts);
    seed::seed(ledger.conn_mut(), Timestamp::now(), &calendar)
        .context("could not put the built-in words in the ledger")?;
    let app = tui::App::new(ledger, paths, config, tz, tui::no_color_from_env());
    tui::run(app)
}
