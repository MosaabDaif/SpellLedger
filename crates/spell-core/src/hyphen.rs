//! Syllables for captured words, from TeX-style hyphenation patterns (Liang's
//! algorithm), using the British patterns that LibreOffice ships (`hyph_en_GB.dic`).
//!
//! A pattern is letters with digits between them: `.ab4i` says "after `ab` at the
//! start of a word, before `i`, the weight is 4". For a word, every pattern that
//! matches anywhere adds its weights at its positions; each position keeps the highest.
//! An odd weight between two letters allows a break there.
//!
//! Hyphenation points aren't quite syllables, but they're close, and the British
//! patterns split on pronunciation rather than on word parts. The file asks for at
//! least 2 letters before a break and 3 after, and that's kept: allowing single
//! letters gave s·erendip·ity, rhyth·m and pharao·h, and still not def·i·nite·ly.

use std::collections::HashMap;

pub struct Patterns {
    /// Letters of a pattern → the weights between and around them (one more than the
    /// number of letters).
    weights: HashMap<String, Vec<u8>>,
    /// The longest pattern, in letters, so matching can stop early.
    longest: usize,
    /// The fewest letters before the first break and after the last, from the file's
    /// LEFTHYPHENMIN and RIGHTHYPHENMIN (2 and 3 for British English).
    left_min: usize,
    right_min: usize,
}

impl Patterns {
    /// Reads a libhyphen `.dic` file: a charset line, then options such as
    /// `LEFTHYPHENMIN 2`, then one pattern per line. Non-standard patterns (with `/`,
    /// which change letters at the break) are skipped: syllables never respell a word.
    pub fn parse(text: &str) -> Patterns {
        let mut weights = HashMap::new();
        let mut longest = 0;
        let (mut left_min, mut right_min) = (1, 1);
        for line in text.lines().skip(1) {
            let line = line.trim();
            let option = |name: &str| line.strip_prefix(name).and_then(|n| n.trim().parse().ok());
            if let Some(n) = option("LEFTHYPHENMIN ") {
                left_min = n;
            }
            if let Some(n) = option("RIGHTHYPHENMIN ") {
                right_min = n;
            }
            let is_option = line.chars().next().is_some_and(|c| c.is_ascii_uppercase());
            if line.is_empty() || line.starts_with('%') || is_option || line.contains('/') {
                continue;
            }
            let mut letters = String::new();
            let mut values = vec![0u8];
            for c in line.chars() {
                match c.to_digit(10) {
                    Some(d) => *values.last_mut().expect("never empty") = d as u8,
                    None => {
                        letters.push(c);
                        values.push(0);
                    }
                }
            }
            longest = longest.max(letters.chars().count());
            weights.insert(letters, values);
        }
        Patterns {
            weights,
            longest,
            left_min,
            right_min,
        }
    }

    /// Where `word` may break: for each gap between letters (1 = after the first
    /// letter), whether a break is allowed. Ignores capitals.
    pub fn breaks(&self, word: &str) -> Vec<bool> {
        let dotted: Vec<char> = std::iter::once('.')
            .chain(word.chars().flat_map(char::to_lowercase))
            .chain(std::iter::once('.'))
            .collect();
        let mut points = vec![0u8; dotted.len() + 1];
        for start in 0..dotted.len() {
            for end in start + 1..=dotted.len().min(start + self.longest) {
                let piece: String = dotted[start..end].iter().collect();
                if let Some(values) = self.weights.get(&piece) {
                    for (k, &v) in values.iter().enumerate() {
                        points[start + k] = points[start + k].max(v);
                    }
                }
            }
        }
        // The gap after letter i (1-based) is points[i + 1], counting the leading dot.
        let n = dotted.len() - 2;
        (1..n)
            .map(|i| points[i + 1] % 2 == 1 && i >= self.left_min && n - i >= self.right_min)
            .collect()
    }

    /// The word split into syllables with `·`: `def·i·nite·ly`. Only words of letters
    /// are split (a phrase, or a word with an apostrophe or hyphen, comes back whole).
    pub fn syllables(&self, word: &str) -> String {
        if word.is_empty() || !word.chars().all(char::is_alphabetic) {
            return word.to_string();
        }
        let mut out = String::new();
        let breaks = self.breaks(word);
        for (i, c) in word.chars().enumerate() {
            if i > 0 && breaks[i - 1] {
                out.push('·');
            }
            out.push(c);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The patterns from `hyph_en_GB.dic` (LibreOffice 24.8, MPL-2.0) that match the
    /// test words, extracted from the full file so the test needs no data files.
    const PATTERNS: &str = include_str!("hyphen_test_patterns.dic");

    #[test]
    fn options_and_odd_patterns_are_skipped() {
        let p = Patterns::parse("UTF-8\nLEFTHYPHENMIN 2\n% a comment\n.ab4i\nc1k/k=k,1,1\n");
        assert_eq!(p.weights.len(), 1);
        assert_eq!(p.weights[".abi"], vec![0, 0, 0, 4, 0]);
    }

    #[test]
    fn weights_land_between_letters() {
        let p = Patterns::parse("UTF-8\na1b\n");
        assert_eq!(p.syllables("abab"), "a·ba·b");
        assert_eq!(p.syllables("ab's"), "ab's", "not only letters: left whole");
    }

    #[test]
    fn british_syllables_for_captured_words() {
        let p = Patterns::parse(PATTERNS);
        for (word, want) in GOLDEN {
            assert_eq!(p.syllables(word), *want, "{word}");
        }
    }

    /// What the British patterns give. Not always the syllables a dictionary shows:
    /// "definitely" comes out def·in·itely, the patterns' own choice.
    const GOLDEN: &[(&str, &str)] = &[
        ("definitely", "def·in·itely"),
        ("outline", "out·line"),
        ("accommodate", "ac·com·mod·ate"),
        ("separate", "sep·ar·ate"),
        ("government", "gov·ern·ment"),
        ("February", "Feb·ru·ary"),
        ("comfortable", "com·fort·able"),
        ("beautiful", "beau·ti·ful"),
        ("rhythm", "rhythm"),
        ("Wednesday", "Wed·nes·day"),
        ("questionnaire", "ques·tion·naire"),
        ("serendipity", "serendip·ity"),
        ("colour", "col·our"),
        ("organise", "or·gan·ise"),
        ("ephemeral", "eph·em·eral"),
        ("restaurant", "res·taur·ant"),
    ];
}
