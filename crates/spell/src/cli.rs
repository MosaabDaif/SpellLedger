//! The commands that run without the TUI: `spell add` and `spell data`.
//!
//! `spell add` must be quick (under 100 ms): it opens the ledger and the read-only
//! dictionary, saves, prints one line and exits. It never asks anything: in batch mode
//! stdin carries the words, so an American spelling is saved in its British form and
//! the line says so.

use std::io::BufRead;
use std::path::Path;

use anyhow::Context;
use jiff::Timestamp;
use spell_core::capture::{self, Added, Capture, Saved};
use spell_core::db::Ledger;
use spell_core::lex::build::{self, FILES, Sources};
use spell_core::lex::{LexError, Lexicon};
use spell_core::options::Options;
use spell_core::paths::{DATA_DIR_VAR, Paths};

/// `spell add <word> [-c sentence] [-s source]`.
pub fn add(
    ledger: &mut Ledger,
    lex: Option<&Lexicon>,
    options: &Options,
    capture: Capture,
) -> anyhow::Result<()> {
    println!("{}", add_one(ledger, lex, options, capture)?.1);
    Ok(())
}

/// `spell add -`: one `word<TAB>sentence<TAB>source` per line. A line that fails is
/// reported and the rest go on; the exit status says if any failed.
pub fn add_batch(
    ledger: &mut Ledger,
    lex: Option<&Lexicon>,
    options: &Options,
) -> anyhow::Result<()> {
    let mut failed = 0;
    for (n, line) in std::io::stdin().lock().lines().enumerate() {
        let line = line.context("could not read stdin")?;
        let Some((word, sentence, source)) = capture::parse_batch_line(&line) else {
            continue;
        };
        let capture = Capture {
            word: &word,
            sentence: sentence.as_deref(),
            source: source.as_deref(),
        };
        match add_one(ledger, lex, options, capture) {
            Ok((_, report)) => println!("{report}"),
            Err(e) => {
                eprintln!("line {}: {e:#}", n + 1);
                failed += 1;
            }
        }
    }
    if failed > 0 {
        anyhow::bail!("{failed} line(s) not saved");
    }
    Ok(())
}

/// Saves one capture: its word's id, and what happened in one line. `spell learn`
/// uses it too.
pub fn add_one(
    ledger: &mut Ledger,
    lex: Option<&Lexicon>,
    options: &Options,
    capture: Capture,
) -> anyhow::Result<(i64, String)> {
    let check = capture::check(lex, capture.word, options.spelling);
    let word = check.british.as_deref().unwrap_or(capture.word);
    // The sentence says what I typed: respell it so the card can gap the British word.
    let sentence = match (&check.british, capture.sentence) {
        (Some(british), Some(s)) => Some(capture::respell(s, capture.word, british)),
        (_, s) => s.map(str::to_string),
    };
    let saved = capture::save(
        ledger.conn_mut(),
        lex,
        Capture {
            word,
            sentence: sentence.as_deref(),
            ..capture
        },
        Timestamp::now(),
    )
    .with_context(|| format!("could not save {}", capture.word))?;
    let mut notes = Vec::new();
    if check.british.is_some() {
        notes.push(format!("you typed the US form {}", capture.word));
    }
    notes.extend(describe(&saved, check.known, lex.is_some()));
    let verb = if saved.new { "saved" } else { "updated" };
    let report = format!(
        "{verb} {}",
        [vec![saved.headword.clone()], notes].concat().join(" · ")
    );
    Ok((saved.word_id, report))
}

/// The notes after "saved word": what the dictionary said, and any warnings. Shared
/// with `:add` in the TUI.
pub fn describe(saved: &Saved, known: Option<bool>, have_lexicon: bool) -> Vec<String> {
    let mut notes = Vec::new();
    match (&saved.pos, &saved.definition) {
        (Some(pos), Some(def)) => notes.push(format!("{pos}: {def}")),
        (None, Some(def)) => notes.push(def.clone()),
        _ if !have_lexicon => notes.push("no dictionary data, so no definition yet".into()),
        _ => {}
    }
    if known == Some(false) {
        notes.push("not in the British word list: check the spelling".into());
    }
    if saved.not_in_sentence {
        notes.push("word not found in the sentence".into());
    }
    if saved.restored {
        notes.push("it's back in practice".into());
    }
    match saved.sentence_added {
        Some(Added::Yes) => notes.push("sentence added to mine".into()),
        Some(Added::Full) => notes.push("it already has 3 of my sentences: not added".into()),
        Some(Added::Already) | None => {}
    }
    notes
}

/// `spell data`: where the dictionary data is, and how to get it.
pub fn data_status(paths: &Paths) -> anyhow::Result<()> {
    match Lexicon::open(&paths.lex_file) {
        Ok(lex) => {
            println!("dictionary data: {}", paths.lex_file.display());
            if let Some(at) = lex.info("built_at") {
                println!("built {at}");
            }
        }
        Err(e) => {
            println!("{e}");
            println!();
            println!("The Nix package builds it and sets {DATA_DIR_VAR}. Elsewhere, download");
            println!("the files below into a directory and run `spell data build <dir>`.");
            println!();
            print_sources();
        }
    }
    Ok(())
}

/// `spell data build <dir>`.
pub fn data_build(dir: &Path, out: &Path) -> anyhow::Result<()> {
    let sources = Sources::in_dir(dir);
    let result = build::build(&sources, out, |step| eprintln!("reading {step}"));
    match result {
        Ok(stats) => {
            println!(
                "wrote {}: {} words, {} spellings, {} definitions ({} rewritten in British spelling), \
                 {} example sentences",
                out.display(),
                stats.words,
                stats.variants,
                stats.senses,
                stats.rewritten,
                stats.sentences
            );
            Ok(())
        }
        Err(e @ LexError::MissingSources(_)) => {
            eprintln!("{e}\n");
            print_sources();
            anyhow::bail!("nothing built")
        }
        Err(e) => Err(e).context("could not build the dictionary data"),
    }
}

/// The source files: name, what it is and how to make it, where from, licence.
fn print_sources() {
    for (name, what, url, licence) in FILES {
        println!("  {name}");
        println!("      {what}");
        println!("      {url} ({licence})");
    }
}
