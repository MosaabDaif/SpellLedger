//! Example sentences for words, chosen when `lex.db` is built.
//!
//! Two corpora, in order of preference:
//! 1. **Tatoeba** (CC BY 2.0 FR): sentences written by people for learners. Clear, but
//!    fond of a few names (Tom, Sami, Yanni …).
//! 2. **Leipzig news 2024** (CC BY-NC 4.0): a fallback for words Tatoeba lacks. Real
//!    usage, sometimes jargon.
//!
//! Every sentence is respelt British first (VarCon, as for WordNet). Then only usable
//! ones are kept: 8–20 words, a capital first and `.`, `!` or `?` last, no quotation
//! marks or brackets (an apostrophe inside a word is fine), and the word in lower case
//! (a capital mid-sentence is a name: "Lucid's sales", "at Serendipity"). Each word
//! keeps its 3 best, lowest score first.

use std::collections::{HashMap, HashSet};

/// Where a sentence came from, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Tatoeba,
    Leipzig,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Tatoeba => "tatoeba",
            Source::Leipzig => "leipzig",
        }
    }

    /// Added to the score, so any Tatoeba sentence beats any Leipzig one.
    fn rank(self) -> i32 {
        match self {
            Source::Tatoeba => 0,
            Source::Leipzig => 1000,
        }
    }
}

/// How many sentences a word keeps.
pub const PER_WORD: usize = 3;

/// Names Tatoeba sentences are often built around.
const NAMES: &[&str] = &[
    "Tom", "Mary", "Sami", "Layla", "Yanni", "Skura", "Mennad", "Baya", "Rima", "Ziri", "John",
    "Ken", "Jim",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub score: i32,
    pub text: String,
    pub source: Source,
}

/// Collects the best sentences for each word of the British list.
pub struct Picker {
    words: HashSet<String>,
    best: HashMap<String, Vec<Kept>>,
}

impl Picker {
    /// `words`: the British list, any case.
    pub fn new<'a>(words: impl IntoIterator<Item = &'a str>) -> Picker {
        Picker {
            words: words.into_iter().map(str::to_lowercase).collect(),
            best: HashMap::new(),
        }
    }

    /// Considers one sentence (already respelt British).
    pub fn offer(&mut self, sentence: &str, source: Source) {
        let sentence = sentence.trim();
        if !usable(sentence) {
            return;
        }
        let tokens = tokens(sentence);
        let base = base_score(sentence, &tokens) + source.rank();
        let mut done = HashSet::new();
        for (i, token) in tokens.iter().enumerate() {
            let lower = token.to_lowercase();
            // Lower case, or capitalised only as the first word.
            let as_word = *token == lower || (i == 0 && *token == capitalised(&lower));
            if !as_word || !self.words.contains(&lower) || !done.insert(lower.clone()) {
                continue;
            }
            // The word right at the start reads less like a natural example.
            let score = base + if i == 0 { 3 } else { 0 };
            self.keep(
                lower,
                Kept {
                    score,
                    text: sentence.to_string(),
                    source,
                },
            );
        }
    }

    fn keep(&mut self, word: String, kept: Kept) {
        let list = self.best.entry(word).or_default();
        if list.iter().any(|k| k.text == kept.text) {
            return;
        }
        if list.len() == PER_WORD && list.last().is_some_and(|worst| worst.score <= kept.score) {
            return;
        }
        let at = list.partition_point(|k| k.score <= kept.score);
        list.insert(at, kept);
        list.truncate(PER_WORD);
    }

    /// (word, rank, sentence) rows, rank 0 the best.
    pub fn into_rows(self) -> impl Iterator<Item = (String, usize, Kept)> {
        self.best.into_iter().flat_map(|(word, list)| {
            list.into_iter()
                .enumerate()
                .map(move |(i, k)| (word.clone(), i, k))
        })
    }
}

/// 8–20 words, a capital first, `.` `!` or `?` last, no quotation marks or brackets.
pub fn usable(s: &str) -> bool {
    let words = s.split_whitespace().count();
    let starts = s.chars().next().is_some_and(char::is_uppercase);
    let ends = s.ends_with(['.', '!', '?']);
    let marks = s.contains(['"', '“', '”', '‘', '«', '»', '(', ')', '[', ']', '{', '}']);
    (8..=20).contains(&words) && starts && ends && !marks && !quote_apostrophe(s)
}

/// An apostrophe used as a quotation mark: not between two letters.
fn quote_apostrophe(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    chars.iter().enumerate().any(|(i, &c)| {
        matches!(c, '\'' | '’')
            && !(i > 0
                && chars[i - 1].is_alphabetic()
                && chars.get(i + 1).is_some_and(|n| n.is_alphabetic()))
    })
}

/// Lower is better: far from 12 words, names, quoting someone, digits.
fn base_score(s: &str, tokens: &[&str]) -> i32 {
    let words = s.split_whitespace().count() as i32;
    let capitals = tokens
        .iter()
        .skip(1)
        .filter(|t| t.starts_with(char::is_uppercase))
        .count() as i32;
    let named = tokens.iter().any(|t| NAMES.contains(t));
    let lower = s.to_lowercase();
    let quoting = [" said", " says", " asked", " told", ":"]
        .iter()
        .any(|q| lower.contains(q));
    let digits = s.chars().any(|c| c.is_ascii_digit());
    (words - 12).abs()
        + 2 * capitals
        + 4 * i32::from(named)
        + 4 * i32::from(quoting)
        + 5 * i32::from(digits)
}

/// Words: runs of letters and inner apostrophes.
pub(crate) fn tokens(s: &str) -> Vec<&str> {
    s.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '’'))
        .map(|t| t.trim_matches(['\'', '’']))
        .filter(|t| !t.is_empty())
        .collect()
}

fn capitalised(lower: &str) -> String {
    let mut chars = lower.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_sentences() {
        assert!(usable(
            "It's amazing how resilient the human body and spirit can be."
        ));
        assert!(!usable("Too short to use."), "fewer than 8 words");
        assert!(
            !usable("she was lucid and aware of what she was doing."),
            "no capital"
        );
        assert!(
            !usable("She was lucid and aware of what she was doing"),
            "no full stop"
        );
        assert!(!usable(
            "He called it “a conundrum” and left the room at once."
        ));
        assert!(!usable(
            "He called it 'a conundrum' and left the room at once quickly."
        ));
        assert!(!usable(
            "The plan (a conundrum) was dropped after a long debate."
        ));
    }

    #[test]
    fn tatoeba_wins_and_three_are_kept() {
        let mut p = Picker::new(["resilient"]);
        p.offer(
            "Beauty supplies tend to be resilient in both good and bad economies.",
            Source::Leipzig,
        );
        p.offer(
            "It's amazing how resilient the human body and spirit can be.",
            Source::Tatoeba,
        );
        p.offer(
            "Children are often more resilient than their parents think they are.",
            Source::Tatoeba,
        );
        p.offer(
            "Some plants are resilient enough to survive a very cold winter here.",
            Source::Tatoeba,
        );
        p.offer(
            "Tom is resilient and always gets back up when he falls over.",
            Source::Tatoeba,
        );
        let rows: Vec<_> = p.into_rows().collect();
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter().all(|(_, _, k)| k.source == Source::Tatoeba),
            "Leipzig only fills gaps"
        );
        assert!(
            !rows.iter().any(|(_, _, k)| k.text.starts_with("Tom")),
            "a name costs"
        );
    }

    #[test]
    fn names_and_starts_are_not_the_word() {
        let mut p = Picker::new(["lucid", "serendipity"]);
        p.offer(
            "Rivian's sales alone are like an order of magnitude larger than Lucid's.",
            Source::Leipzig,
        );
        p.offer(
            "Serendipity is the ability to make happy and unexpected discoveries by accident.",
            Source::Tatoeba,
        );
        let rows: Vec<_> = p.into_rows().collect();
        assert_eq!(rows.len(), 1, "Lucid's is a name");
        assert_eq!(
            rows[0].0, "serendipity",
            "the first word may be capitalised"
        );
    }
}
