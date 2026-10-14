//! Building `lex.db` from the downloaded sources (`spell data build`, and the Nix
//! package at build time). Nothing here runs when the app starts: building takes
//! seconds, and `spell add` must stay fast.
//!
//! The file is written next to its final place and renamed at the end, so a failed
//! build never leaves a broken `lex.db` behind.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::{FORMAT, ISE_LIST, IZE_LIST, LexError, SCHEMA, sentences, varcon, wordnet};

/// The source files, as `spell data build <dir>` expects them in the directory.
#[derive(Clone, Debug)]
pub struct Sources {
    /// The British -ise word list, expanded from Hunspell en_GB-ise with `unmunch`.
    pub ise_words: PathBuf,
    /// The same for en_GB-ize (Oxford spelling).
    pub ize_words: PathBuf,
    /// en_GB-ise's affix file, for its REP table of common misspellings.
    pub affix: PathBuf,
    pub varcon: PathBuf,
    /// Open English WordNet, unpacked.
    pub wordnet: PathBuf,
    pub hyphenation: PathBuf,
    /// Optional: Tatoeba's English sentences, one per line.
    pub tatoeba: PathBuf,
    /// Optional: Leipzig's English news sentences, one per line.
    pub leipzig: PathBuf,
}

/// Each source file: its name in the directory, what it is, where to get it, its
/// licence. `spell data build` prints this table.
pub const FILES: &[(&str, &str, &str, &str)] = &[
    (
        "en_GB-ise.txt",
        "British word list (-ise): `unmunch en_GB.dic en_GB.aff` of Hunspell en_GB-ise",
        "http://wordlist.aspell.net/dicts/",
        "SCOWL licence (permissive)",
    ),
    (
        "en_GB-ize.txt",
        "British word list (-ize): the same for en_GB-ize",
        "http://wordlist.aspell.net/dicts/",
        "SCOWL licence (permissive)",
    ),
    (
        "en_GB-ise.aff",
        "en_GB-ise's en_GB.aff, renamed (its REP table)",
        "http://wordlist.aspell.net/dicts/",
        "SCOWL licence (permissive)",
    ),
    (
        "varcon.txt",
        "VarCon, varcon/varcon.txt in the SCOWL sources",
        "https://github.com/en-wl/wordlist",
        "VarCon licence (permissive)",
    ),
    (
        "english-wordnet-2025.xml",
        "Open English WordNet, unpacked: `gunzip english-wordnet-2025.xml.gz`",
        "https://github.com/globalwordnet/english-wordnet/releases",
        "CC BY 4.0",
    ),
    (
        "hyph_en_GB.dic",
        "British hyphenation patterns (LibreOffice dictionaries)",
        "https://github.com/LibreOffice/dictionaries/tree/master/en",
        "MPL-2.0",
    ),
];

/// Optional sources: without them `lex.db` has no example sentences, and captured words
/// fall back to WordNet's examples.
pub const OPTIONAL: &[(&str, &str, &str, &str)] = &[
    (
        "tatoeba-eng.txt",
        "Tatoeba's English sentences, one per line: the `eng` lines of sentences.csv, text only",
        "https://huggingface.co/datasets/loretoparisi/tatoeba-sentences",
        "CC BY 2.0 FR",
    ),
    (
        "leipzig-eng.txt",
        "Leipzig English news 2024 (1M), one sentence per line, from its parquet file",
        "https://huggingface.co/datasets/Texttechnologylab/leipzig-corpora-collection",
        "CC BY-NC 4.0: never ship it in anything sold",
    ),
];

impl Sources {
    /// The files in `dir`, by the names in [`FILES`].
    pub fn in_dir(dir: &Path) -> Sources {
        let file = |i: usize| dir.join(FILES[i].0);
        Sources {
            ise_words: file(0),
            ize_words: file(1),
            affix: file(2),
            varcon: file(3),
            wordnet: file(4),
            hyphenation: file(5),
            tatoeba: dir.join(OPTIONAL[0].0),
            leipzig: dir.join(OPTIONAL[1].0),
        }
    }

    fn all(&self) -> [&Path; 6] {
        [
            &self.ise_words,
            &self.ize_words,
            &self.affix,
            &self.varcon,
            &self.wordnet,
            &self.hyphenation,
        ]
    }
}

/// What a build wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub words: usize,
    pub variants: usize,
    pub senses: usize,
    pub rewritten: usize,
    /// Example sentences kept (up to 3 per word).
    pub sentences: usize,
}

/// Builds `out` from `sources`. `progress` hears a line per step.
pub fn build(
    sources: &Sources,
    out: &Path,
    mut progress: impl FnMut(&str),
) -> Result<Stats, LexError> {
    let missing: Vec<String> = sources
        .all()
        .iter()
        .filter(|p| !p.exists())
        .map(|p| format!("  {}", p.display()))
        .collect();
    if !missing.is_empty() {
        return Err(LexError::MissingSources(missing.join("\n")));
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|source| read_error(dir, source))?;
    }
    let partial = out.with_extension("db.partial");
    let _ = std::fs::remove_file(&partial);
    let mut conn = Connection::open(&partial)?;
    conn.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
    conn.execute_batch(SCHEMA)?;
    let tx = conn.transaction()?;
    let mut stats = Stats::default();

    progress("word lists");
    let ise = read_list(&sources.ise_words)?;
    let ize = read_list(&sources.ize_words)?;
    {
        let mut lists: HashMap<&str, i64> = HashMap::new();
        for w in &ise {
            *lists.entry(w).or_default() |= ISE_LIST;
        }
        for w in &ize {
            *lists.entry(w).or_default() |= IZE_LIST;
        }
        let mut insert = tx.prepare("INSERT INTO words (word, lists) VALUES (?1, ?2)")?;
        for (word, bits) in &lists {
            insert.execute(params![word, bits])?;
        }
        stats.words = lists.len();
    }

    progress("REP table");
    {
        let affix = read(&sources.affix)?;
        let mut insert = tx.prepare("INSERT INTO rep (pattern, replacement) VALUES (?1, ?2)")?;
        for (from, to) in rep_table(&affix) {
            insert.execute(params![from, to])?;
        }
    }

    progress("VarCon");
    let (lines, _skipped) = varcon::parse(&read_latin1(&sources.varcon)?);
    {
        let mut insert = tx.prepare(
            "INSERT INTO variants (line, word, american, british, oxford)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let code = |m: Option<varcon::Mark>| m.map(|m| m.code().to_string());
        for (n, line) in lines.iter().enumerate() {
            for s in line {
                insert.execute(params![
                    n as i64,
                    s.word,
                    code(s.american),
                    code(s.british),
                    code(s.oxford)
                ])?;
                stats.variants += 1;
            }
        }
    }

    progress("WordNet (this one takes a few seconds)");
    let file = File::open(&sources.wordnet).map_err(|e| read_error(&sources.wordnet, e))?;
    let senses = wordnet::parse(BufReader::new(file)).map_err(|source| LexError::Xml {
        path: sources.wordnet.display().to_string(),
        source,
    })?;
    {
        let british = british_map(&lines, &ise.iter().map(String::as_str).collect());
        let mut insert = tx.prepare(
            "INSERT INTO senses (key, lemma, pos, rank, definition, example)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for s in &senses {
            let definition = britishise(&s.definition, &british);
            let example = s.example.as_deref().map(|e| britishise(e, &british));
            if definition != s.definition {
                stats.rewritten += 1;
            }
            insert.execute(params![
                s.lemma.to_lowercase(),
                s.lemma,
                s.pos,
                s.rank,
                definition,
                example
            ])?;
        }
        stats.senses = senses.len();
    }

    // Example sentences, from the corpora that are there (both are optional).
    let corpora = [
        (&sources.tatoeba, sentences::Source::Tatoeba),
        (&sources.leipzig, sentences::Source::Leipzig),
    ];
    if corpora.iter().any(|(path, _)| path.exists()) {
        let british = british_map(&lines, &ise.iter().map(String::as_str).collect());
        let mut picker = sentences::Picker::new(ise.iter().map(String::as_str));
        // How often each word of either list occurs, in lower case.
        let mut freq: HashMap<String, u32> = ise
            .iter()
            .chain(&ize)
            .map(|w| (w.to_lowercase(), 0))
            .collect();
        for (path, source) in corpora {
            if !path.exists() {
                continue;
            }
            progress(&format!("{} sentences", source.name()));
            for line in read(path)?.lines() {
                let line = britishise(line, &british);
                for token in sentences::tokens(&line) {
                    if let Some(n) = freq.get_mut(&token.to_lowercase()) {
                        *n += 1;
                    }
                }
                picker.offer(&line, source);
            }
        }
        let mut update = tx.prepare("UPDATE words SET freq = ?2 WHERE word = ?1")?;
        for word in ise.iter().chain(&ize) {
            if let Some(&n) = freq.get(&word.to_lowercase())
                && n > 0
            {
                update.execute(params![word, n])?;
            }
        }
        let mut insert = tx.prepare(
            "INSERT INTO sentences (word, rank, score, text, source) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (word, rank, kept) in picker.into_rows() {
            insert.execute(params![
                word,
                rank as i64,
                kept.score,
                kept.text,
                kept.source.name()
            ])?;
            stats.sentences += 1;
        }
    }

    progress("hyphenation patterns");
    let mut info = tx.prepare("INSERT INTO info (key, value) VALUES (?1, ?2)")?;
    info.execute(params!["hyphenation", read(&sources.hyphenation)?])?;
    info.execute(params!["format", FORMAT.to_string()])?;
    info.execute(params!["built_at", build_time().to_string()])?;
    drop(info);
    tx.commit()?;
    conn.execute_batch("ANALYZE; VACUUM;")?;
    drop(conn);
    std::fs::rename(&partial, out).map_err(|e| read_error(out, e))?;
    Ok(stats)
}

/// When the build happened: now, or `SOURCE_DATE_EPOCH` when it's set (Nix sets it),
/// so the same sources always build the same file.
fn build_time() -> jiff::Timestamp {
    std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
        .unwrap_or_else(jiff::Timestamp::now)
}

fn read(path: &Path) -> Result<String, LexError> {
    std::fs::read_to_string(path).map_err(|e| read_error(path, e))
}

/// VarCon is Latin-1, not UTF-8 (piñon, führer): each byte is one character.
fn read_latin1(path: &Path) -> Result<String, LexError> {
    let bytes = std::fs::read(path).map_err(|e| read_error(path, e))?;
    Ok(bytes.iter().map(|&b| char::from(b)).collect())
}

fn read_error(path: &Path, source: std::io::Error) -> LexError {
    LexError::Read {
        path: path.display().to_string(),
        source,
    }
}

/// An expanded word list: one word per line. `unmunch` repeats some words; they're
/// kept once.
fn read_list(path: &Path) -> Result<Vec<String>, LexError> {
    let mut seen = HashSet::new();
    Ok(read(path)?
        .lines()
        .map(str::trim)
        .filter(|w| !w.is_empty() && seen.insert(w.to_string()))
        .map(str::to_string)
        .collect())
}

/// The REP lines of a Hunspell affix file: `REP 90` gives the count, then
/// `REP from to` pairs (`_` stands for a space).
fn rep_table(affix: &str) -> Vec<(String, String)> {
    affix
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next()? == "REP").then_some(())?;
            let (from, to) = (parts.next()?, parts.next()?);
            Some((from.to_string(), to.to_string()))
        })
        .collect()
}

/// American → British spellings for rewriting WordNet's definitions: each American
/// spelling whose line has a British one, unless the British list has the American
/// spelling too (so "computer program" stays).
fn british_map(
    lines: &[Vec<varcon::Spelling>],
    british_list: &HashSet<&str>,
) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in lines {
        let Some(gb) = line
            .iter()
            .find(|s| s.british == Some(varcon::Mark::Preferred))
        else {
            continue;
        };
        for s in line {
            let american = s.american == Some(varcon::Mark::Preferred);
            let british_too = s.british.is_some_and(varcon::Mark::is_good);
            if american && !british_too && !british_list.contains(s.word.as_str()) {
                map.entry(s.word.clone()).or_insert_with(|| gb.word.clone());
            }
        }
    }
    map
}

/// Rewrites each American word in `text` with its British spelling, keeping a
/// capital at the start of a word.
fn britishise(text: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            let lower = word.to_lowercase();
            match map.get(&lower) {
                Some(gb) if word.chars().next().is_some_and(char::is_uppercase) => {
                    let mut chars = gb.chars();
                    out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
                    out.push_str(chars.as_str());
                }
                Some(gb) => out.push_str(gb),
                None => out.push_str(word),
            }
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_alphabetic() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[cfg(test)]
impl Sources {
    /// Writes small source files into `dir`: a handful of words, real in shape.
    pub(crate) fn write_fixtures(dir: &Path) -> Sources {
        let sources = Sources::in_dir(dir);
        let write = |p: &Path, text: &str| std::fs::write(p, text).unwrap();
        write(
            &sources.ise_words,
            "colour\ncolour\norganise\nanalyse\nlearnt\nprogram\nprogramme\nephemeral\noutline\noutlined\nneighbourhood\npractice\npractise\n",
        );
        write(
            &sources.ize_words,
            "colour\norganize\nanalyse\nprogram\nephemeral\n",
        );
        write(&sources.affix, "SET UTF-8\nREP 2\nREP a ei\nREP f ph\n");
        write(
            &sources.varcon,
            "# color <verified> (level 10)\n\
             A Cv DV: color / B C D: colour\n\
             A Z: organize / B: organise\n\
             A C: analyze / B Cv: analyse\n\
             A B. Z: learned / B Zv: learnt\n\
             A C D 1: program / B Dv 2: programme | <N>\n\
             A Cv: neighborhood / B C: neighbourhood\n\
             A B: practice / AV: practise\n\
             A B Z: license / Bv: licence\n\
             A B: meter / Bv: metre\n\
             A: meter / B: metre\n\
             A B. Z: spelled / B Zv: spelt\n",
        );
        write(
            &sources.wordnet,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<LexicalResource><Lexicon id="oewn">
  <LexicalEntry id="e1"><Lemma writtenForm="ephemeral" partOfSpeech="s"/>
    <Sense id="s1" synset="y1"/></LexicalEntry>
  <LexicalEntry id="e2"><Lemma writtenForm="outline" partOfSpeech="n"/>
    <Sense id="s2" synset="y2"/></LexicalEntry>
  <Synset id="y1"><Definition>lasting a very short time</Definition>
    <Example>ephemeral pleasures</Example></Synset>
  <LexicalEntry id="e3"><Lemma writtenForm="lucid" partOfSpeech="a"/>
    <Sense id="s3" synset="y3"/><Sense id="s4" synset="y4"/></LexicalEntry>
  <LexicalEntry id="e4"><Lemma writtenForm="nadir" partOfSpeech="n"/>
    <Sense id="s5" synset="y5"/></LexicalEntry>
  <Synset id="y2"><Definition>the color of a line in the neighborhood; a computer program</Definition></Synset>
  <Synset id="y3"><Definition>lucidly expressed</Definition></Synset>
  <Synset id="y4"><Definition>transparently clear; easily understandable</Definition></Synset>
  <Synset id="y5"><Definition>the nadir point, opposite the zenith</Definition></Synset>
</Lexicon></LexicalResource>"#,
        );
        write(
            &sources.tatoeba,
            "The ephemeral joys of childhood never seem to last for long.\nThey outlined the plan before the meeting started this morning.\nToo short.\n",
        );
        write(
            &sources.hyphenation,
            "UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n1e1p2h\n1em\nem1er\n2l1y\nu1o\n",
        );
        sources
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::Lexicon;
    use crate::test_dir::TempDir;

    #[test]
    fn a_build_counts_what_it_wrote() {
        let dir = TempDir::new("build");
        let sources = Sources::write_fixtures(dir.path());
        let out = dir.path().join("data").join("lex.db");
        let mut steps = Vec::new();
        let stats = build(&sources, &out, |s| steps.push(s.to_string())).unwrap();
        assert_eq!(stats.words, 13, "duplicates kept once; both lists merged");
        assert_eq!(stats.senses, 5);
        assert_eq!(stats.rewritten, 1);
        assert!(steps.iter().any(|s| s.starts_with("WordNet")));
        assert!(!out.with_extension("db.partial").exists());
        Lexicon::open(&out).unwrap();
    }

    #[test]
    fn definitions_are_rewritten_in_british_spelling() {
        let dir = TempDir::new("british");
        let sources = Sources::write_fixtures(dir.path());
        let out = dir.path().join("lex.db");
        build(&sources, &out, |_| {}).unwrap();
        let lex = Lexicon::open(&out).unwrap();
        assert_eq!(
            lex.sense("outline").unwrap().definition,
            "the colour of a line in the neighbourhood; a computer program",
            "program stays: the British list has it"
        );
    }

    #[test]
    fn sentences_are_found_by_any_form_of_the_word() {
        let dir = TempDir::new("sentences");
        let sources = Sources::write_fixtures(dir.path());
        let out = dir.path().join("lex.db");
        let stats = build(&sources, &out, |_| {}).unwrap();
        assert!(stats.sentences >= 2);
        let lex = Lexicon::open(&out).unwrap();
        assert_eq!(
            lex.sentences("ephemeral"),
            vec!["The ephemeral joys of childhood never seem to last for long.".to_string()]
        );
        assert_eq!(
            lex.sentences("outline").len(),
            1,
            "outlined is a form of outline"
        );
    }

    #[test]
    fn missing_sources_are_listed() {
        let dir = TempDir::new("missing");
        let err = build(
            &Sources::in_dir(dir.path()),
            &dir.path().join("lex.db"),
            |_| {},
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("en_GB-ise.txt") && err.contains("hyph_en_GB.dic"),
            "{err}"
        );
    }

    #[test]
    fn britishise_keeps_capitals_and_punctuation() {
        let map: HashMap<String, String> = [("color".to_string(), "colour".to_string())].into();
        assert_eq!(britishise("Color, color.", &map), "Colour, colour.");
    }

    #[test]
    fn varcon_is_read_as_latin1() {
        let dir = TempDir::new("latin1");
        let path = dir.path().join("varcon.txt");
        std::fs::write(&path, b"_: pinyon / _v: pi\xf1on\n").unwrap();
        let text = read_latin1(&path).unwrap();
        assert_eq!(text, "_: pinyon / _v: pi\u{f1}on\n");
    }

    #[test]
    fn rep_lines_become_pairs() {
        assert_eq!(
            rep_table("REP 2\nREP a ei\nREP shun cion\nTRY abc\n"),
            vec![("a".into(), "ei".into()), ("shun".into(), "cion".into())]
        );
    }
}
