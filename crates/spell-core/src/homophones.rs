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
    fn every_word_is_lower_case() {
        for set in SETS {
            for word in *set {
                assert_eq!(*word, word.to_lowercase());
            }
        }
    }
}
