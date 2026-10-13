//! Spellings that are both British: `learnt` and `learned` are both correct in
//! British English, so typing either is right. Practice grades an accepted variant
//! as correct (with a note), and M4's check never flags one.
//!
//! VarCon's British markings will add to this from M3; this hand-kept list covers the
//! pack words and the common past tenses.

/// Pairs of equally British spellings.
pub const ACCEPTED: &[(&str, &str)] = &[
    ("learnt", "learned"),
    ("spelt", "spelled"),
    ("dreamt", "dreamed"),
    ("burnt", "burned"),
    ("leapt", "leaped"),
    ("spoilt", "spoiled"),
    ("smelt", "smelled"),
    ("spilt", "spilled"),
    ("dwelt", "dwelled"),
    ("kneeled", "knelt"),
];

/// True if `typed` is an accepted British alternative to `target` (ignoring case).
pub fn is_accepted(typed: &str, target: &str) -> bool {
    let (typed, target) = (typed.to_lowercase(), target.to_lowercase());
    ACCEPTED
        .iter()
        .any(|&(a, b)| (a == typed && b == target) || (b == typed && a == target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_count() {
        assert!(is_accepted("learned", "learnt"));
        assert!(is_accepted("Learnt", "learned"));
        assert!(!is_accepted("learnd", "learnt"));
        assert!(
            !is_accepted("judgment", "judgement"),
            "an Americanism, not a variant"
        );
    }
}
