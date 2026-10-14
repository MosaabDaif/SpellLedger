//! Suggestions for a misspelling: `z=` in the check editor, `:try` and `spell try`.
//!
//! Candidates come from the British word list for the `spelling` option:
//! 1. Hunspell's REP table of common misspellings: a replacement that makes a word
//!    (`alot` → `a lot`, `fone` → `phone`) ranks first;
//! 2. any word within two edits by our alignment distance (a swapped pair is one
//!    edit), or one edit for an attempt of three letters or fewer;
//! 3. two words run together (`infact`), when both halves are common words: each at
//!    least a thousandth as frequent as the most common word, and not a name (only
//!    `I` may be capitalised). Rarer halves make nonsense such as `wens day` for
//!    `wensday`, `public ally` for `publically` or `Al right` for `alright`.
//!
//! They are ranked by fewer edits (a REP hit counts as one, so `fone` → `phone` sits with
//! the one-edit words), then sounding the same (a [phonetic](crate::phonetic) key; a
//! swapped pair such as `teh` is a typing slip and counts as sounding right), then a
//! REP hit, then how common the word is in the sentence corpora (`wierd` is one edit
//! from weird, wired and wield; weird and wired sound right, and weird is commoner).
//! Of two spellings that differ only in capitals (friend, Friend), the one with fewer
//! capitals is offered; `london` still gets `London`.

use std::cmp::Reverse;
use std::collections::HashMap;

use crate::align;
use crate::lex::Lexicon;
use crate::options::Spelling;
use crate::phonetic;

#[derive(Clone, Debug)]
struct Candidate {
    word: String,
    rep: bool,
    edits: usize,
    freq: u32,
}

/// Up to `limit` suggestions for `attempt`, best first.
pub fn suggest(lex: &Lexicon, attempt: &str, spelling: Spelling, limit: usize) -> Vec<String> {
    let attempt = attempt.trim().replace('\u{2019}', "'");
    let typed = attempt.to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    let letters = typed.chars().count();
    let max_edits = if letters <= 3 { 1 } else { 2 };
    let mut found: HashMap<String, Candidate> = HashMap::new();
    let mut add = |c: Candidate| {
        // The attempt itself is no suggestion, but its capitalised form can be.
        if c.word == attempt {
            return;
        }
        let key = c.word.to_lowercase();
        let better = |old: &Candidate| {
            (!c.rep, c.edits, capitals(&c.word)) < (!old.rep, old.edits, capitals(&old.word))
        };
        if found.get(&key).is_none_or(better) {
            found.insert(key, c);
        }
    };

    // 1. REP: each replacement at each place it fits.
    for (from, to) in lex.rep() {
        for (at, _) in typed.match_indices(&from) {
            let fixed = format!(
                "{}{}{}",
                &typed[..at],
                to.replace('_', " "),
                &typed[at + from.len()..]
            );
            if let Some(word) = words_form(lex, &fixed, spelling) {
                add(Candidate {
                    edits: align::distance(&typed, &word),
                    freq: lex.freq(&word),
                    word,
                    rep: true,
                });
            }
        }
    }

    // 2. Every word within reach.
    let mut most = 0;
    for (word, freq) in lex.all_words(spelling) {
        most = most.max(freq);
        if word.chars().count().abs_diff(letters) > max_edits {
            continue;
        }
        let edits = align::distance(&typed, word);
        if edits <= max_edits {
            add(Candidate {
                word: word.to_string(),
                rep: false,
                edits,
                freq,
            });
        }
    }

    // 3. Two words run together, both common. A split is as common as its rarer half.
    // Each half has two letters at least, or is `a` or `I`.
    let chars: Vec<char> = typed.chars().collect();
    for split in 1..chars.len() {
        let left: String = chars[..split].iter().collect();
        let right: String = chars[split..].iter().collect();
        let fits = |part: &str| part.chars().count() >= 2 || part == "a" || part == "i";
        if !fits(&left) || !fits(&right) {
            continue;
        }
        let Some(word) = words_form(lex, &format!("{left} {right}"), spelling) else {
            continue;
        };
        let named = word.split(' ').any(|w| w != "I" && capitals(w) > 0);
        let freq = word.split(' ').map(|w| lex.freq(w)).min().unwrap_or(0);
        if !named && u64::from(freq) * 1_000 >= u64::from(most).max(1) {
            add(Candidate {
                word,
                rep: false,
                edits: 1,
                freq,
            });
        }
    }

    let sound = phonetic::key(&typed);
    let sounds_right = |word: &str| phonetic::key(word) == sound || is_one_swap(&typed, word);
    let mut ranked: Vec<Candidate> = found.into_values().collect();
    ranked.sort_by_key(|c| {
        (
            if c.rep { c.edits.min(1) } else { c.edits },
            !sounds_right(&c.word),
            !c.rep,
            Reverse(c.freq),
            c.word.clone(),
        )
    });
    ranked.into_iter().take(limit).map(|c| c.word).collect()
}

/// How many capital letters a word has.
fn capitals(word: &str) -> usize {
    word.chars().filter(|c| c.is_uppercase()).count()
}

/// The only difference is two neighbouring letters the wrong way round (`teh`).
fn is_one_swap(typed: &str, word: &str) -> bool {
    let ops = align::align(typed, word);
    let edits: Vec<&align::Op> = ops.iter().filter(|op| op.is_edit()).collect();
    matches!(edits.as_slice(), [align::Op::Swap { .. }])
}

/// `text` as the word list writes it, if every space-separated part is a word:
/// `wednesday` → `Wednesday`, `a lot` → `a lot`. `None` if a part isn't a word.
fn words_form(lex: &Lexicon, text: &str, spelling: Spelling) -> Option<String> {
    let parts: Option<Vec<String>> = text
        .split(' ')
        .map(|part| {
            if part.is_empty() {
                None
            } else if lex.has_exact(part) && lex.is_word(part, spelling) {
                Some(part.to_string())
            } else {
                // Only in the list with a capital: a name, a day, `I`.
                let capital = capitalised(part);
                (lex.has_exact(&capital) && lex.is_word(&capital, spelling)).then_some(capital)
            }
        })
        .collect();
    parts.map(|p| p.join(" "))
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::build::{Sources, build};
    use crate::test_dir::TempDir;

    /// A small British list holding the golden words and their likely rivals, with
    /// sentences that make the common ones common.
    fn lexicon(dir: &TempDir) -> Lexicon {
        let sources = Sources::write_fixtures(dir.path());
        let words = [
            "separate",
            "definitely",
            "defiantly",
            "receive",
            "believe",
            "weird",
            "wired",
            "wield",
            "accommodate",
            "embarrass",
            "occurrence",
            "until",
            "government",
            "environment",
            "rhythm",
            "tomorrow",
            "Wednesday",
            "February",
            "a",
            "lot",
            "allot",
            "in",
            "fact",
            "phone",
            "fine",
            "one",
            "lose",
            "loose",
            "travelled",
            "realise",
            "analyse",
            "colour",
            "outline",
            "out",
            "line",
            "I",
            // `wens day` is two words, but wens is too rare to suggest.
            "wens",
            "day",
            // Rare or named halves: `public ally`, `Al right` are never offered.
            "public",
            "ally",
            "publicly",
            "Al",
            "right",
            // Rivals for the ranking rules: a capitalised twin, a name, and the
            // neighbours of `teh` and `wich`.
            "friend",
            "Friend",
            "London",
            "the",
            "tea",
            "tee",
            "Te",
            "which",
            "Wis",
        ];
        std::fs::write(&sources.ise_words, words.join("\n")).unwrap();
        std::fs::write(&sources.ize_words, words.join("\n")).unwrap();
        std::fs::write(
            &sources.affix,
            "REP 3\nREP alot a_lot\nREP f ph\nREP ch s\n",
        )
        .unwrap();
        // Weird is said more than wired, in these sentences.
        std::fs::write(
            &sources.tatoeba,
            "That was a weird thing to say.\nIt was weird.\nThe house was wired.\n\
             In fact, it was weird.\n",
        )
        .unwrap();
        let out = dir.path().join("lex.db");
        build(&sources, &out, |_| {}).unwrap();
        Lexicon::open(&out).unwrap()
    }

    #[test]
    fn golden_misspellings_suggest_their_word_first() {
        let dir = TempDir::new("suggest");
        let lex = lexicon(&dir);
        for (typed, word) in [
            ("seperate", "separate"),
            ("definately", "definitely"),
            ("recieve", "receive"),
            ("beleive", "believe"),
            ("wierd", "weird"),
            ("accomodate", "accommodate"),
            ("embarass", "embarrass"),
            ("occurence", "occurrence"),
            ("untill", "until"),
            ("goverment", "government"),
            ("enviroment", "environment"),
            ("rythm", "rhythm"),
            ("tommorrow", "tomorrow"),
            ("wensday", "Wednesday"),
            ("febuary", "February"),
            ("alot", "a lot"),
            ("fone", "phone"),
            ("infact", "in fact"),
            ("traveled", "travelled"),
            ("frend", "friend"),
            ("london", "London"),
            ("teh", "the"),
            ("wich", "which"),
            ("publically", "publicly"),
        ] {
            let got = suggest(&lex, typed, Spelling::Ise, 3);
            assert_eq!(
                got.first().map(String::as_str),
                Some(word),
                "{typed}: {got:?}"
            );
        }
    }

    #[test]
    fn rivals_follow_and_the_limit_holds() {
        let dir = TempDir::new("suggest-rivals");
        let lex = lexicon(&dir);
        let got = suggest(&lex, "wierd", Spelling::Ise, 3);
        assert_eq!(got, ["weird", "wired", "wield"]);
        assert_eq!(suggest(&lex, "wierd", Spelling::Ise, 1).len(), 1);
        assert!(suggest(&lex, "", Spelling::Ise, 3).is_empty());
        assert!(
            !suggest(&lex, "alright", Spelling::Ise, 9).contains(&"Al right".to_string()),
            "a name is no half of a split"
        );
        assert!(
            !suggest(&lex, "separate", Spelling::Ise, 3).contains(&"separate".to_string()),
            "never the word itself"
        );
    }
}
