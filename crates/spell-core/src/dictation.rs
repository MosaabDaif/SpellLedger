//! `:listen`: dictation. Text-to-speech reads a sentence, I type it, and it's scored
//! word by word.
//!
//! - **Sentences** come from my own (captured, then the others of mine), then the
//!   built-in examples, in turn across sessions (`meta` keeps the place), or from a
//!   text file, split into sentences.
//! - **Scoring** lines my words up with the sentence's (an edit distance over whole
//!   words), ignoring case and punctuation. Each sentence word is right, typed wrong
//!   (with the letters' proof marks), or left out; extra words I typed are noted.
//! - **Accuracy** is words right out of the sentence's words, added per day to `daily`
//!   (`dictation_words`, `dictation_correct`). The text itself is never kept.

use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::align::{Op, align};
use crate::day;

/// Where `:listen` goes on from, in `meta`.
pub const NEXT_KEY: &str = "listen_next";

/// Every sentence `:listen` can read, mine first.
pub fn sentences(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut all: Vec<String> = conn
        .prepare(
            "SELECT text FROM (
                 SELECT captured_sentence AS text, 0 AS mine, captured_at AS at, id AS n
                 FROM words WHERE deleted_at IS NULL AND captured_sentence IS NOT NULL
                 UNION ALL
                 SELECT s.text, 0, s.added_at, s.rowid + 1000000000
                 FROM my_sentences s JOIN words w ON w.id = s.word_id
                 WHERE w.deleted_at IS NULL
                 UNION ALL
                 SELECT example, 1, created_at, id
                 FROM words WHERE deleted_at IS NULL AND example IS NOT NULL
             ) ORDER BY mine, at, n",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut seen = std::collections::HashSet::new();
    all.retain(|s: &String| !s.trim().is_empty() && seen.insert(s.clone()));
    Ok(all)
}

/// A text split into sentences: at `.`, `!` or `?` followed by a space or the end, and
/// at blank lines. Line breaks inside a sentence become spaces.
pub fn split(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    for paragraph in text.split("\n\n") {
        let flat = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut start = 0;
        let chars: Vec<(usize, char)> = flat.char_indices().collect();
        for (i, &(at, c)) in chars.iter().enumerate() {
            let ends = matches!(c, '.' | '!' | '?')
                && chars.get(i + 1).is_none_or(|&(_, next)| next == ' ');
            if ends {
                let end = at + c.len_utf8();
                sentences.push(flat[start..end].trim().to_string());
                start = end;
            }
        }
        sentences.push(flat[start..].trim().to_string());
    }
    sentences.retain(|s| s.chars().any(char::is_alphanumeric));
    sentences
}

/// A sentence word, and what I made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    Right(String),
    /// Typed wrong: what I typed, the word, and the letters' alignment.
    Wrong {
        typed: String,
        word: String,
        ops: Vec<Op>,
    },
    Missing(String),
}

impl Word {
    pub fn is_right(&self) -> bool {
        matches!(self, Word::Right(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    /// The sentence's words, in order.
    pub words: Vec<Word>,
    /// Words I typed that aren't in the sentence.
    pub extra: Vec<String>,
}

impl Score {
    pub fn right(&self) -> usize {
        self.words.iter().filter(|w| w.is_right()).count()
    }

    pub fn total(&self) -> usize {
        self.words.len()
    }
}

/// The words of a text, without punctuation: letters, digits, apostrophes and hyphens
/// inside a word (`don't`, `well-known`). Curly apostrophes count as straight.
pub fn words(text: &str) -> Vec<String> {
    text.replace(['\u{2019}', '\u{2018}'], "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .map(|w| w.trim_matches(|c| c == '\'' || c == '-'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Scores what I typed against the sentence.
pub fn score(sentence: &str, typed: &str) -> Score {
    let target = words(sentence);
    let mine = words(typed);
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    // Edit distance over words: a word left out or added costs 1; a substitution costs 1
    // if the two look alike (a misspelling), else 2, so it's never preferred to a
    // word left out and another added.
    let sub_cost = |a: &str, b: &str| {
        if same(a, b) {
            0
        } else if alike(a, b) {
            1
        } else {
            2
        }
    };
    let (n, m) = (target.len(), mine.len());
    let mut cost = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in cost.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in cost[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let sub = cost[i - 1][j - 1] + sub_cost(&target[i - 1], &mine[j - 1]);
            cost[i][j] = sub.min(cost[i - 1][j] + 1).min(cost[i][j - 1] + 1);
        }
    }
    // Back from the end: a substitution where it's as cheap, so a misspelling is a
    // wrong word rather than a missing one and an extra one.
    let (mut i, mut j) = (n, m);
    let mut out = Vec::new();
    let mut extra = Vec::new();
    while i > 0 || j > 0 {
        if i > 0 && j > 0 {
            let matched = same(&target[i - 1], &mine[j - 1]);
            if cost[i][j] == cost[i - 1][j - 1] + sub_cost(&target[i - 1], &mine[j - 1]) {
                let word = target[i - 1].clone();
                out.push(if matched {
                    Word::Right(word)
                } else {
                    let typed = mine[j - 1].clone();
                    let ops = align(&typed.to_lowercase(), &word.to_lowercase());
                    Word::Wrong { typed, word, ops }
                });
                i -= 1;
                j -= 1;
                continue;
            }
        }
        if i > 0 && cost[i][j] == cost[i - 1][j] + 1 {
            out.push(Word::Missing(target[i - 1].clone()));
            i -= 1;
        } else {
            extra.push(mine[j - 1].clone());
            j -= 1;
        }
    }
    out.reverse();
    extra.reverse();
    Score { words: out, extra }
}

/// Two different words that look like a misspelling of each other: at most half the
/// longer one's letters differ (a letter edit distance).
fn alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (
        a.to_lowercase().chars().collect(),
        b.to_lowercase().chars().collect(),
    );
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (diagonal + usize::from(ca != cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()] * 2 <= a.len().max(b.len())
}

/// Adds a sentence's score to the day's dictation counts.
pub fn record(conn: &Connection, day: Date, score: &Score) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO daily (day, dictation_words, dictation_correct) VALUES (?1, ?2, ?3)
         ON CONFLICT (day) DO UPDATE SET
             dictation_words = dictation_words + excluded.dictation_words,
             dictation_correct = dictation_correct + excluded.dictation_correct",
        params![day::key(day), score.total() as i64, score.right() as i64],
    )?;
    Ok(())
}

/// (words, right) dictated from `from` to `to`, both included.
pub fn totals(conn: &Connection, from: Date, to: Date) -> rusqlite::Result<(u32, u32)> {
    conn.query_row(
        "SELECT COALESCE(SUM(dictation_words), 0), COALESCE(SUM(dictation_correct), 0)
         FROM daily WHERE day >= ?1 AND day <= ?2",
        params![day::key(from), day::key(to)],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use jiff::civil::date;

    #[test]
    fn scoring_ignores_case_and_punctuation() {
        let s = score(
            "The colour, I think, is lovely!",
            "the colour i think is lovely",
        );
        assert_eq!((s.right(), s.total()), (6, 6));
        assert!(s.extra.is_empty());
    }

    #[test]
    fn a_misspelt_word_is_wrong_with_its_marks() {
        let s = score("I received the parcel.", "I recieved the parcel");
        assert_eq!((s.right(), s.total()), (3, 4));
        let Word::Wrong { typed, word, ops } = &s.words[1] else {
            panic!("a wrong word: {:?}", s.words)
        };
        assert_eq!((typed.as_str(), word.as_str()), ("recieved", "received"));
        assert!(!ops.is_empty());
    }

    #[test]
    fn left_out_and_extra_words() {
        let s = score("We met at the station.", "We met the big station");
        assert_eq!(s.words[2], Word::Missing("at".into()));
        assert_eq!(s.extra, ["big"]);
        assert_eq!((s.right(), s.total()), (4, 5));
        let empty = score("Two words.", "");
        assert_eq!((empty.right(), empty.total()), (0, 2));
    }

    #[test]
    fn words_keep_apostrophes_and_hyphens() {
        assert_eq!(
            words("Don’t stop: it’s a well-known ‘fact’."),
            ["Don't", "stop", "it's", "a", "well-known", "fact"]
        );
    }

    #[test]
    fn a_text_splits_into_sentences() {
        let text =
            "Dear Ann,\n\nThanks for the parcel. It came\non Tuesday! Was it\nheavy? Mr. Smith";
        assert_eq!(
            split(text),
            [
                "Dear Ann,",
                "Thanks for the parcel.",
                "It came on Tuesday!",
                "Was it heavy?",
                "Mr.",
                "Smith"
            ]
        );
    }

    #[test]
    fn mine_come_before_the_built_in_examples() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let calendar = crate::day::Calendar::new(jiff::tz::TimeZone::UTC, 4);
        crate::seed::seed(ledger.conn_mut(), jiff::Timestamp::UNIX_EPOCH, &calendar).unwrap();
        ledger
            .conn()
            .execute(
                "UPDATE words SET captured_sentence = 'My own sentence.', captured_at = 5
                 WHERE headword = 'colour'",
                [],
            )
            .unwrap();
        let all = sentences(ledger.conn()).unwrap();
        assert_eq!(all[0], "My own sentence.");
        assert!(all.len() > 100, "and every built-in example");
    }

    #[test]
    fn accuracy_adds_up_per_day() {
        let ledger = Ledger::open_in_memory().unwrap();
        let conn = ledger.conn();
        record(conn, date(2026, 10, 1), &score("a b c d", "a b c x")).unwrap();
        record(conn, date(2026, 10, 1), &score("a b", "a b")).unwrap();
        record(conn, date(2026, 10, 3), &score("a b", "")).unwrap();
        assert_eq!(
            totals(conn, date(2026, 10, 1), date(2026, 10, 1)).unwrap(),
            (6, 5)
        );
        assert_eq!(
            totals(conn, date(2026, 10, 1), date(2026, 10, 7)).unwrap(),
            (8, 5)
        );
    }
}
