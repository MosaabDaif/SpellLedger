//! `:export csv` and `:import csv`: my words in and out as CSV, with the columns
//! `word, definition, sentence, tip` and a header row.
//!
//! - Export writes the words I added myself (captured, learnt or imported), not the
//!   built-in ones, which ship with the app. The sentence is the first of mine.
//! - Import adds each row's word as a capture, so new ones come first among new words.
//!   A word already mine keeps what it has: a missing definition or tip is filled in,
//!   and the sentence joins mine (up to 3). With dictionary data, an American spelling
//!   becomes British and a word not in the British list is skipped and named, so a
//!   card never drills a misspelling.
//!
//! The format is RFC 4180: fields with a comma, quote or line break are quoted, and a
//! quote inside one is doubled. Parsed in-house.

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::capture::{self, Capture};
use crate::lex::Lexicon;
use crate::options::Spelling;

pub const HEADER: [&str; 4] = ["word", "definition", "sentence", "tip"];

/// A quote opened and never closed.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: a quoted field is never closed")]
pub struct Unclosed {
    pub line: usize,
}

/// The rows of a CSV text, each with the line it starts on. Blank lines are skipped.
pub fn parse(text: &str) -> Result<Vec<(usize, Vec<String>)>, Unclosed> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let (mut line, mut row_line) = (1, 1);
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => {
                if c == '\n' {
                    line += 1;
                }
                field.push(c);
            }
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') if chars.peek() == Some(&'\n') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                push_row(&mut rows, row_line, std::mem::take(&mut row));
                line += 1;
                row_line = line;
            }
            (false, c) => field.push(c),
        }
    }
    if quoted {
        return Err(Unclosed { line: row_line });
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        push_row(&mut rows, row_line, row);
    }
    Ok(rows)
}

fn push_row(rows: &mut Vec<(usize, Vec<String>)>, line: usize, row: Vec<String>) {
    if !(row.len() == 1 && row[0].trim().is_empty()) {
        rows.push((line, row));
    }
}

/// One CSV line (no line ending), each field quoted only when it must be.
pub fn line(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|f| {
            if f.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", f.replace('"', "\"\""))
            } else {
                f.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// My words as CSV, oldest first, with the header.
pub fn export(conn: &Connection) -> rusqlite::Result<(String, usize)> {
    let mut stmt = conn.prepare(
        "SELECT headword, COALESCE(definition, ''), COALESCE(captured_sentence, ''),
                COALESCE(tip, '')
         FROM words
         WHERE deleted_at IS NULL AND (origin NOT LIKE 'builtin%' OR captured_at IS NOT NULL)
         ORDER BY created_at, id",
    )?;
    let rows: Vec<[String; 4]> = stmt
        .query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))?
        .collect::<rusqlite::Result<_>>()?;
    let mut text = line(&HEADER) + "\n";
    for row in &rows {
        let fields: Vec<&str> = row.iter().map(String::as_str).collect();
        text.push_str(&line(&fields));
        text.push('\n');
    }
    Ok((text, rows.len()))
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// New words.
    pub added: usize,
    /// Rows for words already mine (only what they lacked is filled in).
    pub updated: usize,
    /// Rows left out, and why: `line 4: recieve isn't in the British word list`.
    pub skipped: Vec<String>,
}

/// Imports CSV text (see the module docs).
pub fn import(
    conn: &mut Connection,
    lex: Option<&Lexicon>,
    spelling: Spelling,
    text: &str,
    now: Timestamp,
) -> Result<Imported, ImportError> {
    let mut rows = parse(text)?;
    let header = |row: &[String]| {
        row.first()
            .is_some_and(|f| f.trim().eq_ignore_ascii_case("word"))
    };
    if rows.first().is_some_and(|(_, row)| header(row)) {
        rows.remove(0);
    }
    let mut imported = Imported::default();
    for (line, row) in rows {
        let field = |i: usize| row.get(i).map(|f| f.trim()).filter(|f| !f.is_empty());
        let Some(typed) = field(0) else {
            imported.skipped.push(format!("line {line}: no word"));
            continue;
        };
        let check = capture::check(lex, typed, spelling);
        if check.known == Some(false) {
            imported.skipped.push(format!(
                "line {line}: {typed} isn't in the British word list"
            ));
            continue;
        }
        let word = check.british.as_deref().unwrap_or(typed);
        let (definition, sentence, tip) = (field(1), field(2), field(3));
        if import_row(conn, lex, word, definition, sentence, tip, now)? {
            imported.added += 1;
        } else {
            imported.updated += 1;
        }
    }
    Ok(imported)
}

/// One row: a new word saved as a capture (true), or a word already mine filled in.
fn import_row(
    conn: &mut Connection,
    lex: Option<&Lexicon>,
    word: &str,
    definition: Option<&str>,
    sentence: Option<&str>,
    tip: Option<&str>,
    now: Timestamp,
) -> rusqlite::Result<bool> {
    let headword = capture::headword_for(conn, lex, word)?;
    let live: Option<(i64, bool)> = conn
        .query_row(
            "SELECT id, captured_sentence IS NOT NULL FROM words
             WHERE headword = ?1 AND deleted_at IS NULL",
            [&headword],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (id, new) = match live {
        // Already mine: nothing it has is replaced, and it isn't made a capture again.
        Some((id, has_sentence)) => {
            match sentence {
                Some(text) if has_sentence => {
                    capture::add_sentence(conn, id, text, None, now)?;
                }
                Some(text) => {
                    conn.execute(
                        "UPDATE words SET captured_sentence = ?2 WHERE id = ?1",
                        params![id, text],
                    )?;
                }
                None => {}
            }
            (id, false)
        }
        None => {
            let saved = capture::save(
                conn,
                lex,
                Capture {
                    word: &headword,
                    sentence,
                    source: None,
                },
                now,
            )?;
            (saved.word_id, true)
        }
    };
    // Mine over the dictionary's for a new word; for an old one, only what's missing.
    conn.execute(
        "UPDATE words SET
            definition = CASE WHEN ?4 OR definition IS NULL THEN COALESCE(?2, definition)
                              ELSE definition END,
            tip        = CASE WHEN ?4 OR tip IS NULL THEN COALESCE(?3, tip) ELSE tip END
         WHERE id = ?1",
        params![id, definition, tip, new],
    )?;
    Ok(new)
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{0}")]
    Csv(#[from] Unclosed),
    #[error("could not write the ledger: {0}")]
    Sql(#[from] rusqlite::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;

    #[test]
    fn parses_quotes_commas_and_line_breaks() {
        let text = "word,definition\r\n\"a, b\",\"say \"\"hi\"\"\"\n\nlast,\"two\nlines\"";
        assert_eq!(
            parse(text).unwrap(),
            vec![
                (1, vec!["word".into(), "definition".into()]),
                (2, vec!["a, b".into(), "say \"hi\"".into()]),
                (4, vec!["last".into(), "two\nlines".into()]),
            ]
        );
        assert_eq!(parse("a,\"open").unwrap_err(), Unclosed { line: 1 });
    }

    #[test]
    fn a_line_round_trips() {
        let fields = ["plain", "a, comma", "a \"quote\"", "two\nlines", ""];
        let text = line(&fields);
        assert_eq!(
            text,
            "plain,\"a, comma\",\"a \"\"quote\"\"\",\"two\nlines\","
        );
        assert_eq!(parse(&text).unwrap()[0].1, fields);
    }

    fn ledger() -> Ledger {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let calendar = crate::day::Calendar::new(jiff::tz::TimeZone::UTC, 4);
        crate::seed::seed(ledger.conn_mut(), Timestamp::UNIX_EPOCH, &calendar).unwrap();
        ledger
    }

    #[test]
    fn import_adds_new_words_and_fills_in_mine() {
        let mut ledger = ledger();
        let now = Timestamp::UNIX_EPOCH;
        let text = "word,definition,sentence,tip\n\
                    serendipity,luck in finding things,\"By serendipity, we met.\",ser-en-DIP\n\
                    colour,,The colour faded.,\n\
                    ,orphan,,\n";
        let imported = import(ledger.conn_mut(), None, Spelling::Ise, text, now).unwrap();
        assert_eq!(imported.added, 1);
        assert_eq!(imported.updated, 1, "colour is built in");
        assert_eq!(imported.skipped, ["line 4: no word"]);
        let (definition, tip, sentence): (String, String, String) = ledger
            .conn()
            .query_row(
                "SELECT definition, tip, captured_sentence FROM words WHERE headword = 'serendipity'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (definition.as_str(), tip.as_str(), sentence.as_str()),
            (
                "luck in finding things",
                "ser-en-DIP",
                "By serendipity, we met."
            )
        );
        let (colour_tip, captured): (Option<String>, Option<i64>) = ledger
            .conn()
            .query_row(
                "SELECT tip, captured_at FROM words WHERE headword = 'colour'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(colour_tip.is_some(), "the built-in tip stays");
        assert_eq!(captured, None, "a built-in word isn't made a capture");
    }

    #[test]
    fn export_then_import_changes_nothing() {
        let mut ledger = ledger();
        let now = Timestamp::UNIX_EPOCH;
        let text = "serendipity,luck,\"By serendipity, we met.\",\n";
        import(ledger.conn_mut(), None, Spelling::Ise, text, now).unwrap();
        let (exported, n) = export(ledger.conn()).unwrap();
        assert_eq!(n, 1, "built-in words aren't exported");
        assert_eq!(
            exported,
            "word,definition,sentence,tip\nserendipity,luck,\"By serendipity, we met.\",\n"
        );
        let again = import(ledger.conn_mut(), None, Spelling::Ise, &exported, now).unwrap();
        assert_eq!((again.added, again.updated), (0, 1));
        let sentences: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM my_sentences", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sentences, 0, "the same sentence isn't added twice");
    }
}
