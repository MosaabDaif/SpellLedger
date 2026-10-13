//! What kind of mistake it was.
//!
//! Every miss gets one or more labels. A label has a one-line fix tip and the pattern
//! pack that teaches it, all in the one table [`LABELS`].
//!
//! How a miss is labelled, in order:
//! 1. **Americanism** first: my attempt is the word's American form (`color`).
//! 2. **Homophone**: my attempt is a real word in the target's trap set (`loose` for
//!    `lose`).
//! 3. Otherwise each edit from the alignment gets a **mechanical** label (wrong vowel,
//!    missing double letter …), and the word's tags add **rule** labels where the edit
//!    fits the rule: a vowel slip in a word tagged `unstressed` is an "unstressed
//!    vowel", a missing consonant in a word tagged `silent` is a "silent letter".
//!
//! Rule labels come first, as they say why; the mechanical ones say what.

use serde::{Deserialize, Serialize};

use crate::align::{Op, same_letter};
use crate::homophones;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    // Rule labels.
    Americanism,
    Homophone,
    OurRe,
    IseYse,
    LDoubling,
    PracticePractise,
    SuffixRule,
    IeEi,
    YToI,
    UnstressedVowel,
    DoubleConsonant,
    SilentLetter,
    // Mechanical labels.
    WrongVowel,
    MissingVowel,
    MissingConsonant,
    MissingDouble,
    ExtraDouble,
    ExtraLetter,
    WrongConsonant,
    SwappedLetters,
    WordBoundary,
    Apostrophe,
}

pub struct LabelInfo {
    pub label: Label,
    /// Stable: stored in `attempts.labels`. Never rename one.
    pub key: &'static str,
    pub name: &'static str,
    pub tip: &'static str,
    /// The pack that drills the pattern.
    pub pack: &'static str,
}

const fn info(
    label: Label,
    key: &'static str,
    name: &'static str,
    tip: &'static str,
    pack: &'static str,
) -> LabelInfo {
    LabelInfo {
        label,
        key,
        name,
        tip,
        pack,
    }
}

/// Every label: its key, name, fix tip and pack. The one place to change a tip.
pub const LABELS: &[LabelInfo] = &[
    info(
        Label::Americanism,
        "americanism",
        "Americanism",
        "Prose is British: colour, centre, organise. Leave code American.",
        "british-oneoffs",
    ),
    info(
        Label::Homophone,
        "homophone",
        "homophone",
        "Same sound, different word: choose by meaning (lose a game, loose clothes).",
        "homophones",
    ),
    info(
        Label::OurRe,
        "our_re",
        "-our/-re",
        "British -our and -re: colour, centre. But humorous and glamorous drop the u.",
        "our-re",
    ),
    info(
        Label::IseYse,
        "ise_yse",
        "-ise/-yse",
        "British -ise and -yse: organise, analyse. Size, prize and capsize keep the z.",
        "ise-yse",
    ),
    info(
        Label::LDoubling,
        "l_doubling",
        "L-doubling",
        "British doubles the l before -ed, -er, -ing: travelled. But enrol, fulfil, skilful.",
        "double-l",
    ),
    info(
        Label::PracticePractise,
        "practice_practise",
        "practice/practise",
        "Noun with c, verb with s: a practice, to practise (like advice, advise).",
        "noun-verb",
    ),
    info(
        Label::SuffixRule,
        "suffix_rule",
        "suffix rule",
        "Before a vowel suffix drop the silent e (making), double a short final consonant (stopped).",
        "suffix",
    ),
    info(
        Label::IeEi,
        "ie_ei",
        "ie/ei",
        "i before e, except after c: believe, receive. Weird and seize break it: learn them.",
        "ie-ei-y-i",
    ),
    info(
        Label::YToI,
        "y_to_i",
        "y→i",
        "Consonant + y becomes i before a suffix: happy, happily; busy, business.",
        "ie-ei-y-i",
    ),
    info(
        Label::UnstressedVowel,
        "unstressed_vowel",
        "unstressed vowel",
        "Find the word family: definite ← finite, relevant ← relate.",
        "unstressed",
    ),
    info(
        Label::DoubleConsonant,
        "double_consonant",
        "double consonant",
        "Count the consonants syllable by syllable: ac-com-mo-date.",
        "double-consonants",
    ),
    info(
        Label::SilentLetter,
        "silent_letter",
        "silent letter",
        "Say it as it's spelt: Wed-nes-day, gov-ern-ment, rhy-thm.",
        "double-silent",
    ),
    info(
        Label::WrongVowel,
        "wrong_vowel",
        "wrong vowel",
        "Say the vowel slowly, or find a related word where it's stressed.",
        "unstressed",
    ),
    info(
        Label::MissingVowel,
        "missing_vowel",
        "missing vowel",
        "Say every syllable: dif-fer-ent, in-ter-est-ing.",
        "unstressed",
    ),
    info(
        Label::MissingConsonant,
        "missing_consonant",
        "missing consonant",
        "Say it as it's spelt and count the consonants.",
        "double-silent",
    ),
    info(
        Label::MissingDouble,
        "missing_double",
        "missing double letter",
        "Count the consonants syllable by syllable: ac-com-mo-date.",
        "double-consonants",
    ),
    info(
        Label::ExtraDouble,
        "extra_double",
        "extra double letter",
        "One consonant here: un-til, to-mor-row.",
        "double-consonants",
    ),
    info(
        Label::ExtraLetter,
        "extra_letter",
        "extra letter",
        "Read it letter by letter: one letter too many.",
        "everyday",
    ),
    info(
        Label::WrongConsonant,
        "wrong_consonant",
        "wrong consonant",
        "Say it slowly and listen for each consonant.",
        "everyday",
    ),
    info(
        Label::SwappedLetters,
        "swapped_letters",
        "swapped letters",
        "Two letters the wrong way round: spell the tricky pair aloud.",
        "ie-ei-y-i",
    ),
    info(
        Label::WordBoundary,
        "word_boundary",
        "word boundary",
        "One word or two? A lot is two; outline is one.",
        "homophones",
    ),
    info(
        Label::Apostrophe,
        "apostrophe",
        "apostrophe",
        "The apostrophe marks missing letters: it's = it is; its = belonging to it.",
        "homophones",
    ),
];

impl Label {
    pub fn info(self) -> &'static LabelInfo {
        LABELS
            .iter()
            .find(|i| i.label == self)
            .expect("every label is in LABELS")
    }

    pub fn from_key(key: &str) -> Option<Label> {
        LABELS.iter().find(|i| i.key == key).map(|i| i.label)
    }
}

/// What the classifier knows about the word besides its spelling.
#[derive(Clone, Copy, Debug, Default)]
pub struct WordFacts<'a> {
    /// Pack ids and features from the word's tags: `unstressed`, `silent`, `double` …
    pub tags: &'a [String],
    /// The American spelling, if it differs.
    pub us_form: Option<&'a str>,
}

impl WordFacts<'_> {
    fn has(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}

/// Labels a miss. `ops` is the alignment of `typed` against `target`.
pub fn classify(typed: &str, target: &str, ops: &[Op], facts: WordFacts) -> Vec<Label> {
    let mut labels = Vec::new();
    let push = |labels: &mut Vec<Label>, label| {
        if !labels.contains(&label) {
            labels.push(label);
        }
    };

    if facts
        .us_form
        .is_some_and(|us| us.eq_ignore_ascii_case(typed.trim()))
    {
        push(&mut labels, Label::Americanism);
        // The British pattern behind it, if the word belongs to one.
        for (tag, label) in [
            ("our-re", Label::OurRe),
            ("ise-yse", Label::IseYse),
            ("double-l", Label::LDoubling),
        ] {
            if facts.has(tag) {
                push(&mut labels, label);
            }
        }
        return labels;
    }
    if homophones::is_trap(typed.trim(), target) {
        // practice for practise: also the noun/verb rule that tells them apart.
        if facts.has("noun-verb") {
            return vec![Label::Homophone, Label::PracticePractise];
        }
        return vec![Label::Homophone];
    }

    let mut rules = Vec::new();
    let mut mechanical = Vec::new();
    for edit in edits(typed, target, ops) {
        push(&mut mechanical, edit.label);
        for rule in rule_labels(&edit, facts) {
            push(&mut rules, rule);
        }
    }
    for label in rules.into_iter().chain(mechanical) {
        push(&mut labels, label);
    }
    labels
}

/// One edit, with what the rules need to know about it.
struct Edit {
    op: Op,
    label: Label,
    /// Where it happened in the target, counted from the end (0 = the last letter).
    from_end: usize,
}

/// Walks the ops, giving each edit its mechanical label.
fn edits(typed: &str, target: &str, ops: &[Op]) -> Vec<Edit> {
    let a: Vec<char> = typed.chars().collect();
    let b: Vec<char> = target.chars().collect();
    // Is the letter at `i` of `s` one of a doubled pair?
    let doubled = |s: &[char], i: usize, c: char| {
        (i > 0 && same_letter(s[i - 1], c)) || s.get(i + 1).is_some_and(|&n| same_letter(n, c))
    };
    let (mut ti, mut gi) = (0, 0);
    let mut out = Vec::new();
    for &op in ops {
        let from_end = b.len().saturating_sub(gi + 1);
        let label = match op {
            Op::Match { .. } => None,
            // A space or hyphen for a letter, or the other way round: one word or two.
            Op::Sub { typed, target } if is_joiner(typed) || is_joiner(target) => {
                Some(Label::WordBoundary)
            }
            Op::Sub { typed, target } if is_apostrophe(typed) || is_apostrophe(target) => {
                Some(Label::Apostrophe)
            }
            Op::Sub { target, .. } if is_vowel(target) => Some(Label::WrongVowel),
            // A y that sounds like a vowel: pyjamas, rhythm.
            Op::Sub { typed, target } if same_letter(target, 'y') && is_vowel(typed) => {
                Some(Label::WrongVowel)
            }
            Op::Sub { .. } => Some(Label::WrongConsonant),
            Op::Missing(' ') | Op::Extra(' ') => Some(Label::WordBoundary),
            Op::Missing(c) | Op::Extra(c) if is_apostrophe(c) => Some(Label::Apostrophe),
            Op::Missing(c) if doubled(&b, gi, c) => Some(Label::MissingDouble),
            Op::Missing(c) if is_vowel(c) => Some(Label::MissingVowel),
            Op::Missing(_) => Some(Label::MissingConsonant),
            Op::Extra(c) if doubled(&a, ti, c) => Some(Label::ExtraDouble),
            Op::Extra(_) => Some(Label::ExtraLetter),
            Op::Swap { .. } => Some(Label::SwappedLetters),
        };
        if let Some(label) = label {
            out.push(Edit {
                op,
                label,
                from_end,
            });
        }
        let (typed_step, target_step) = match op {
            Op::Match { .. } | Op::Sub { .. } => (1, 1),
            Op::Extra(_) => (1, 0),
            Op::Missing(_) => (0, 1),
            Op::Swap { .. } => (2, 2),
        };
        ti += typed_step;
        gi += target_step;
    }
    out
}

/// The rule labels an edit earns from the word's tags.
fn rule_labels(edit: &Edit, facts: WordFacts) -> Vec<Label> {
    use Label::*;
    let letters: Vec<char> = match edit.op {
        Op::Sub { typed, target } => vec![typed, target],
        Op::Extra(c) | Op::Missing(c) => vec![c],
        Op::Swap { first, second } => vec![first, second],
        Op::Match { .. } => vec![],
    };
    let involves = |set: &[char]| {
        letters
            .iter()
            .any(|c| set.iter().any(|s| same_letter(*c, *s)))
    };
    let mut out = Vec::new();
    let mut rule = |tag: &str, applies: bool, label: Label| {
        if applies && facts.has(tag) {
            out.push(label);
        }
    };
    let vowel_slip = matches!(edit.label, WrongVowel | MissingVowel);
    let double_slip = matches!(edit.label, MissingDouble | ExtraDouble);
    // The ending (colour, centre), or the u itself anywhere: humorous drops it.
    rule("our-re", edit.from_end < 3 || involves(&['u']), OurRe);
    rule("ise-yse", involves(&['s', 'z', 'y']), IseYse);
    rule("double-l", involves(&['l']), LDoubling);
    rule(
        "noun-verb",
        involves(&['c']) && involves(&['s']),
        PracticePractise,
    );
    rule("suffix", edit.from_end < 5, SuffixRule);
    rule("ie-ei", involves(&['i']) && involves(&['e']), IeEi);
    rule("y-i", involves(&['y']) && involves(&['i']), YToI);
    rule("unstressed", vowel_slip, UnstressedVowel);
    rule("double", double_slip, DoubleConsonant);
    rule(
        "silent",
        matches!(edit.label, MissingConsonant | MissingDouble | MissingVowel),
        SilentLetter,
    );
    out
}

fn is_vowel(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
}

/// A space or a hyphen: what joins or splits words.
fn is_joiner(c: char) -> bool {
    matches!(c, ' ' | '-')
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::align;

    /// Labels for `typed` against `target`, for a word with these tags and US form.
    fn labels(typed: &str, target: &str, tags: &[&str], us: Option<&str>) -> Vec<&'static str> {
        let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
        let facts = WordFacts {
            tags: &tags,
            us_form: us,
        };
        classify(typed, target, &align(typed, target), facts)
            .into_iter()
            .map(|l| l.info().key)
            .collect()
    }

    /// A golden case: typed, target, the word's tags, its US form, the label keys.
    type Case = (
        &'static str,
        &'static str,
        &'static [&'static str],
        Option<&'static str>,
        &'static [&'static str],
    );

    /// The golden misspellings from the spec, with the tags their words carry in the
    /// built-in packs.
    #[test]
    fn golden_labels() {
        let cases: &[Case] = &[
            (
                "seperate",
                "separate",
                &["unstressed"],
                None,
                &["unstressed_vowel", "wrong_vowel"],
            ),
            (
                "definately",
                "definitely",
                &["unstressed"],
                None,
                &["unstressed_vowel", "wrong_vowel"],
            ),
            (
                "recieve",
                "receive",
                &["ie-ei"],
                None,
                &["ie_ei", "swapped_letters"],
            ),
            (
                "beleive",
                "believe",
                &["ie-ei"],
                None,
                &["ie_ei", "swapped_letters"],
            ),
            (
                "wierd",
                "weird",
                &["ie-ei"],
                None,
                &["ie_ei", "swapped_letters"],
            ),
            (
                "accomodate",
                "accommodate",
                &["double"],
                None,
                &["double_consonant", "missing_double"],
            ),
            (
                "embarass",
                "embarrass",
                &["double"],
                None,
                &["double_consonant", "missing_double"],
            ),
            (
                "occurence",
                "occurrence",
                &["double"],
                None,
                &["double_consonant", "missing_double"],
            ),
            ("untill", "until", &[], None, &["extra_double"]),
            (
                "goverment",
                "government",
                &["silent"],
                None,
                &["silent_letter", "missing_consonant"],
            ),
            (
                "enviroment",
                "environment",
                &["silent"],
                None,
                &["silent_letter", "missing_consonant"],
            ),
            (
                "rythm",
                "rhythm",
                &["silent"],
                None,
                &["silent_letter", "missing_consonant"],
            ),
            (
                "tommorrow",
                "tomorrow",
                &["double"],
                None,
                &["double_consonant", "extra_double"],
            ),
            (
                "wensday",
                "Wednesday",
                &["silent"],
                None,
                &["silent_letter", "missing_consonant", "missing_vowel"],
            ),
            (
                "febuary",
                "February",
                &["silent"],
                None,
                &["silent_letter", "missing_consonant"],
            ),
            (
                "color",
                "colour",
                &["our-re"],
                Some("color"),
                &["americanism", "our_re"],
            ),
            (
                "realize",
                "realise",
                &["ise-yse"],
                Some("realize"),
                &["americanism", "ise_yse"],
            ),
            (
                "analyze",
                "analyse",
                &["ise-yse"],
                Some("analyze"),
                &["americanism", "ise_yse"],
            ),
            (
                "traveled",
                "travelled",
                &["double-l"],
                Some("traveled"),
                &["americanism", "l_doubling"],
            ),
            ("out line", "outline", &[], None, &["word_boundary"]),
            ("alot", "a lot", &["homophones"], None, &["word_boundary"]),
            ("loose", "lose", &["homophones"], None, &["homophone"]),
        ];
        for (typed, target, tags, us, want) in cases {
            assert_eq!(
                labels(typed, target, tags, *us),
                *want,
                "{typed} for {target}"
            );
        }
    }

    /// The American spelling of one word is the British spelling of another: a
    /// homophone slip (with a meaning tip on screen), never an Americanism.
    #[test]
    fn british_words_that_look_american_are_homophones() {
        for (typed, target) in [
            ("curb", "kerb"),
            ("story", "storey"),
            ("tire", "tyre"),
            ("check", "cheque"),
            ("program", "programme"),
            ("meter", "metre"),
        ] {
            let tags = ["british-oneoffs"];
            assert_eq!(
                labels(typed, target, &tags, None),
                ["homophone"],
                "{typed} for {target}"
            );
            assert!(crate::homophones::meaning_tip(typed, target).is_some());
        }
    }

    /// Slips the M2 review found mislabelled.
    #[test]
    fn review_regressions() {
        let cases: &[Case] = &[
            (
                "humourous",
                "humorous",
                &["our-re"],
                None,
                &["our_re", "extra_letter"],
            ),
            (
                "glamourous",
                "glamorous",
                &["our-re"],
                None,
                &["our_re", "extra_letter"],
            ),
            (
                "heigth",
                "height",
                &["ie-ei-y-i", "ie-ei"],
                None,
                &["swapped_letters"],
            ),
            (
                "busness",
                "business",
                &["silent"],
                None,
                &["silent_letter", "missing_vowel"],
            ),
            ("every-day", "every day", &[], None, &["word_boundary"]),
            ("pijamas", "pyjamas", &[], None, &["wrong_vowel"]),
            (
                "practice",
                "practise",
                &["noun-verb"],
                None,
                &["homophone", "practice_practise"],
            ),
            (
                "license",
                "licence",
                &["noun-verb"],
                None,
                &["homophone", "practice_practise"],
            ),
        ];
        for (typed, target, tags, us, want) in cases {
            assert_eq!(
                labels(typed, target, tags, *us),
                *want,
                "{typed} for {target}"
            );
        }
    }

    #[test]
    fn rule_labels_need_the_tag() {
        // The same slip in a word without the `unstressed` tag is only mechanical.
        assert_eq!(labels("seperate", "separate", &[], None), ["wrong_vowel"]);
    }

    #[test]
    fn more_patterns() {
        assert_eq!(
            labels("centre", "center", &[], None),
            ["swapped_letters"],
            "no our-re tag: just the swap"
        );
        assert_eq!(
            labels("center", "centre", &["our-re"], Some("center")),
            ["americanism", "our_re"]
        );
        assert_eq!(
            labels("practise", "practice", &["noun-verb"], None),
            ["homophone", "practice_practise"],
            "the other real word is a homophone trap, and the rule tells them apart"
        );
        assert_eq!(
            labels("stoped", "stopped", &["suffix"], None),
            ["suffix_rule", "missing_double"]
        );
        assert_eq!(
            labels("happyly", "happily", &["y-i"], None),
            ["y_to_i", "wrong_vowel"]
        );
        assert_eq!(labels("theyre", "they're", &[], None), ["apostrophe"]);
        assert_eq!(
            labels("grammer", "grammar", &["unstressed"], None),
            ["unstressed_vowel", "wrong_vowel"]
        );
    }

    #[test]
    fn every_label_has_a_unique_key_and_its_pack() {
        let mut keys: Vec<&str> = LABELS.iter().map(|l| l.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), LABELS.len());
        for info in LABELS {
            assert_eq!(Label::from_key(info.key), Some(info.label));
            assert!(!info.tip.is_empty() && !info.pack.is_empty());
        }
    }

    #[test]
    fn keys_are_what_the_ledger_stores() {
        let json = serde_json::to_string(&[Label::UnstressedVowel, Label::YToI]).unwrap();
        assert_eq!(json, r#"["unstressed_vowel","y_to_i"]"#);
    }
}
