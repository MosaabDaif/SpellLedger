//! Right or wrong: comparing an answer with the word.
//!
//! - Spaces at the ends don't count, and runs of spaces count as one.
//! - A curly apostrophe is the same as a straight one.
//! - Capitals: a difference only in capitals is correct, with a note (`capital W`).
//! - An accepted British variant (`learned` for `learnt`) is correct, with a note.
//! - With `spelling = "oxford"`, the -ize form of an -ise word is correct (`organize`),
//!   but -yse stays required (`analyse`, never `analyze`).

use crate::align::same_letter;
use crate::options::Spelling;
use crate::variants;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// Right. The note says what was different but allowed.
    Correct {
        note: Option<String>,
    },
    Wrong,
}

impl Verdict {
    pub fn is_correct(&self) -> bool {
        matches!(self, Verdict::Correct { .. })
    }
}

/// Tidies an answer for comparing: trimmed, single spaces, straight apostrophes.
pub fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['\u{2019}', '\u{2018}'], "'")
}

/// What grading needs to know besides the two spellings.
#[derive(Clone, Copy, Debug)]
pub struct Rules<'a> {
    pub spelling: Spelling,
    /// The word's American form: under Oxford spelling, its -ize form is accepted.
    pub us_form: Option<&'a str>,
    /// What Oxford spelling also accepts for this word, from VarCon (`lex.db`): every
    /// word, not only the packs' ones. Empty without dictionary data.
    pub oxford_forms: &'a [String],
}

impl Default for Rules<'_> {
    fn default() -> Self {
        Rules {
            spelling: Spelling::Ise,
            us_form: None,
            oxford_forms: &[],
        }
    }
}

pub fn grade(typed: &str, target: &str, rules: Rules) -> Verdict {
    let (typed, target) = (normalise(typed), normalise(target));
    if typed == target {
        return Verdict::Correct { note: None };
    }
    let same_letters = typed.chars().count() == target.chars().count()
        && typed
            .chars()
            .zip(target.chars())
            .all(|(a, b)| same_letter(a, b));
    if same_letters {
        return Verdict::Correct {
            note: Some(capital_note(&typed, &target)),
        };
    }
    if variants::is_accepted(&typed, &target) {
        return Verdict::Correct {
            note: Some(format!(
                "{typed} is British too; the pack spells it {target}"
            )),
        };
    }
    let oxford = rules
        .oxford_forms
        .iter()
        .any(|f| f.eq_ignore_ascii_case(&typed))
        || rules
            .us_form
            .is_some_and(|us| is_ize_form(&target, us) && typed.eq_ignore_ascii_case(us));
    if rules.spelling == Spelling::Oxford && oxford {
        return Verdict::Correct {
            note: Some(format!("Oxford spelling; the pack spells it {target}")),
        };
    }
    Verdict::Wrong
}

/// Whether `us` is `target` with -is- turned into -iz- and nothing else: organise and
/// organize. Analyse and analyze don't qualify (a y before the s), nor do colour and color.
pub(crate) fn is_ize_form(target: &str, us: &str) -> bool {
    let (t, u): (Vec<char>, Vec<char>) = (target.chars().collect(), us.chars().collect());
    t != u
        && t.len() == u.len()
        && (0..t.len())
            .all(|i| t[i] == u[i] || (t[i] == 's' && u[i] == 'z' && i > 0 && t[i - 1] == 'i'))
}

/// `capital W`, or `lower-case b` for the first letter whose case differs.
fn capital_note(typed: &str, target: &str) -> String {
    let b = typed
        .chars()
        .zip(target.chars())
        .find(|(a, b)| a != b)
        .map(|(_, b)| b)
        .expect("only called when the case differs");
    if b.is_uppercase() {
        format!("capital {b}")
    } else {
        format!("lower-case {b}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(typed: &str, target: &str) -> Option<String> {
        match grade(typed, target, Rules::default()) {
            Verdict::Correct { note } => note,
            Verdict::Wrong => panic!("{typed} should be right for {target}"),
        }
    }

    #[test]
    fn exact_answers_are_right_without_a_note() {
        assert_eq!(note("outline", "outline"), None);
        assert_eq!(note("  a   lot ", "a lot"), None, "spaces are tidied");
        assert_eq!(note("it\u{2019}s", "it's"), None, "curly apostrophe");
    }

    #[test]
    fn capitals_are_right_with_a_note() {
        assert_eq!(note("wednesday", "Wednesday").unwrap(), "capital W");
        assert_eq!(note("Separate", "separate").unwrap(), "lower-case s");
    }

    #[test]
    fn british_variants_are_right_with_a_note() {
        assert_eq!(
            note("learned", "learnt").unwrap(),
            "learned is British too; the pack spells it learnt"
        );
    }

    #[test]
    fn oxford_spelling_accepts_ize_but_not_yze() {
        let oxford = |us| Rules {
            spelling: Spelling::Oxford,
            us_form: Some(us),
            oxford_forms: &[],
        };
        assert!(grade("organize", "organise", oxford("organize")).is_correct());
        assert!(grade("realizing", "realising", oxford("realizing")).is_correct());
        assert_eq!(
            grade("analyze", "analyse", oxford("analyze")),
            Verdict::Wrong
        );
        assert_eq!(grade("color", "colour", oxford("color")), Verdict::Wrong);
        let ise = Rules {
            spelling: Spelling::Ise,
            us_form: Some("organize"),
            oxford_forms: &[],
        };
        assert_eq!(grade("organize", "organise", ise), Verdict::Wrong);
        // From VarCon, for a word with no US form in a pack.
        let forms = vec!["recognize".to_string()];
        let lex = Rules {
            spelling: Spelling::Oxford,
            us_form: None,
            oxford_forms: &forms,
        };
        assert!(grade("recognize", "recognise", lex).is_correct());
        assert_eq!(grade("organize", "organise", ise), Verdict::Wrong);
    }

    #[test]
    fn misspellings_are_wrong() {
        assert_eq!(
            grade("seperate", "separate", Rules::default()),
            Verdict::Wrong
        );
        assert_eq!(grade("color", "colour", Rules::default()), Verdict::Wrong);
        assert_eq!(grade("", "outline", Rules::default()), Verdict::Wrong);
    }
}
