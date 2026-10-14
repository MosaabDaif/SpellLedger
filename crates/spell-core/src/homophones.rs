//! Homophone traps and one-word/two-word traps: sets of real words that sound the
//! same (or nearly), where writing one for another is a slip a spell checker can't
//! see. Used by the classifier (the "homophone" label) and, from M4, by `:check`.
//!
//! One constant table, not stored in the ledger; it isn't editable in v1.

/// Each set lists words that are mistaken for one another.
pub const SETS: &[&[&str]] = &[
    &["affect", "effect"],
    &["lose", "loose"],
    &["its", "it's"],
    &["a lot", "allot"],
    &["every day", "everyday"],
    &["maybe", "may be"],
    &["their", "there", "they're"],
    &["principal", "principle"],
    &["stationary", "stationery"],
    &["complement", "compliment"],
    &["whose", "who's"],
    &["than", "then"],
    &["practice", "practise"],
    &["licence", "license"],
    &["advice", "advise"],
    &["device", "devise"],
    &["your", "you're"],
    &["to", "too", "two"],
    &["accept", "except"],
    &["quiet", "quite"],
    &["weather", "whether"],
    &["storey", "story"],
    &["metre", "meter"],
    &["programme", "program"],
    &["cheque", "check"],
    &["tyre", "tire"],
    &["kerb", "curb"],
];

/// The words `:check` flags as traps, for me to confirm. Not every word of [`SETS`]:
/// their, its, to and than would be flagged in every sentence. These are the ones
/// worth a second look: a noun/verb pair British English spells apart, a pair that
/// sounds alike and means something else, and the one-word form of `every day`.
pub const CHECK_TRAPS: &[&str] = &[
    "loose",
    "affect",
    "effect",
    "practice",
    "practise",
    "licence",
    "license",
    "principal",
    "principle",
    "stationary",
    "stationery",
    "complement",
    "compliment",
    "everyday",
    "allot",
];

/// What tells the words of a set apart, by meaning. Pairs where the American
/// spelling of one word is the British spelling of another (a kerb, to curb) need
/// this more than a spelling rule: both are right, in their own sense.
const MEANINGS: &[(&[&str], &str)] = &[
    (
        &["kerb", "curb"],
        "A kerb is the edge of the pavement; to curb something is to hold it back.",
    ),
    (
        &["storey", "story"],
        "A storey is a floor of a building; a story is something you tell or read.",
    ),
    (
        &["tyre", "tire"],
        "A tyre goes round a wheel; to tire is to make or get tired.",
    ),
    (
        &["cheque", "check"],
        "A cheque pays money from a bank account; to check is to make sure.",
    ),
    (
        &["programme", "program"],
        "A programme is on TV or a plan of events; a program runs on a computer.",
    ),
    (
        &["metre", "meter"],
        "A metre is a length; a meter measures something (a gas meter).",
    ),
];

/// The meaning tip for a slip between two words of a set, if the set has one.
pub fn meaning_tip(typed: &str, target: &str) -> Option<&'static str> {
    let (typed, target) = (typed.trim().to_lowercase(), target.to_lowercase());
    MEANINGS
        .iter()
        .find(|(set, _)| set.contains(&typed.as_str()) && set.contains(&target.as_str()))
        .map(|(_, tip)| *tip)
}

/// The words `word` is commonly confused with (not including itself), ignoring case.
pub fn confused_with(word: &str) -> Vec<&'static str> {
    let word = word.to_lowercase();
    SETS.iter()
        .filter(|set| set.iter().any(|w| *w == word))
        .flat_map(|set| set.iter().copied())
        .filter(|w| *w != word)
        .collect()
}

/// True if `typed` is a real word that's a known trap for `target`: `loose` for `lose`.
pub fn is_trap(typed: &str, target: &str) -> bool {
    let typed = typed.to_lowercase().replace('\u{2019}', "'");
    confused_with(target).contains(&typed.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traps_go_both_ways() {
        assert!(is_trap("loose", "lose"));
        assert!(is_trap("lose", "loose"));
        assert!(is_trap("There", "their"));
        assert!(is_trap("it\u{2019}s", "its"), "curly apostrophe");
        assert!(!is_trap("lose", "lose"), "the word itself isn't a trap");
        assert!(!is_trap("loss", "lose"));
    }

    #[test]
    fn meaning_tips_tell_the_pairs_apart() {
        assert!(meaning_tip("curb", "kerb").unwrap().contains("pavement"));
        assert!(
            meaning_tip("Story", "storey").is_some(),
            "either order, any case"
        );
        assert_eq!(
            meaning_tip("loose", "lose"),
            None,
            "only the pairs that have one"
        );
        for (set, _) in MEANINGS {
            assert!(SETS.contains(set), "{set:?} is a homophone set too");
        }
    }

    #[test]
    fn every_word_is_lower_case() {
        for set in SETS {
            for word in *set {
                assert_eq!(*word, word.to_lowercase());
            }
        }
    }
}
