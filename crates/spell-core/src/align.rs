//! Aligning what I typed with the right spelling.
//!
//! Optimal string alignment (the restricted Damerau–Levenshtein distance): the fewest
//! single-letter edits that turn the attempt into the target, where an edit is a
//! substitution, a letter too many, a letter missing, or two neighbours swapped.
//! "Restricted" means a swapped pair is never edited again, which is what a
//! spelling mistake looks like (`recieve`), and keeps the table simple.
//!
//! The backtrace turns the table into [`Op`]s, one per column of the proof-marks view.
//! Letters compare without case, and a curly apostrophe matches a straight one, so
//! `Wednesday` vs `wednesday` or `it’s` vs `it's` aren't edits.

use serde::{Deserialize, Serialize};

/// One step from the attempt to the target. Each keeps the letters as typed and as
/// they should be, for the proof-marks view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// The same letter in both.
    Match { typed: char, target: char },
    /// A wrong letter in the right place.
    Sub { typed: char, target: char },
    /// A letter I typed that the target doesn't have.
    Extra(char),
    /// A letter the target has that I left out.
    Missing(char),
    /// Two neighbours the wrong way round: the target has `first` then `second`,
    /// I typed `second` then `first`.
    Swap { first: char, second: char },
}

impl Op {
    pub fn is_edit(self) -> bool {
        !matches!(self, Op::Match { .. })
    }
}

/// Whether two letters are the same for spelling: case and apostrophe style don't count.
pub fn same_letter(a: char, b: char) -> bool {
    fold(a) == fold(b)
}

fn fold(c: char) -> char {
    match c {
        '\u{2019}' | '\u{2018}' => '\'',
        // One lower-case letter is enough for every letter in English words.
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// The ops that turn `typed` into `target`, in reading order.
pub fn align(typed: &str, target: &str) -> Vec<Op> {
    let a: Vec<char> = typed.chars().collect();
    let b: Vec<char> = target.chars().collect();
    let d = distance_table(&a, &b);

    // Walk back from the bottom-right corner, preferring a match, then a swap, then a
    // substitution, then an extra or missing letter. The order only matters when two
    // edits cost the same, and this one reads most naturally ("ie for ei" rather than
    // "i missing, i extra").
    let (mut i, mut j) = (a.len(), b.len());
    let mut ops = Vec::new();
    while i > 0 || j > 0 {
        let here = d[i][j];
        // A doubled letter written once too often or too few (`untill`, `accomodate`):
        // mark the second of the pair, so `until` reads as itself plus one more `l`.
        if i > 1 && same_letter(a[i - 1], a[i - 2]) && here == d[i - 1][j] + 1 {
            ops.push(Op::Extra(a[i - 1]));
            i -= 1;
        } else if j > 1 && same_letter(b[j - 1], b[j - 2]) && here == d[i][j - 1] + 1 {
            ops.push(Op::Missing(b[j - 1]));
            j -= 1;
        } else if i > 0 && j > 0 && same_letter(a[i - 1], b[j - 1]) && here == d[i - 1][j - 1] {
            ops.push(Op::Match {
                typed: a[i - 1],
                target: b[j - 1],
            });
            i -= 1;
            j -= 1;
        } else if i > 1 && j > 1 && is_swap(&a, &b, i, j) && here == d[i - 2][j - 2] + 1 {
            ops.push(Op::Swap {
                first: b[j - 2],
                second: b[j - 1],
            });
            i -= 2;
            j -= 2;
        } else if i > 0 && j > 0 && here == d[i - 1][j - 1] + 1 {
            ops.push(Op::Sub {
                typed: a[i - 1],
                target: b[j - 1],
            });
            i -= 1;
            j -= 1;
        } else if i > 0 && here == d[i - 1][j] + 1 {
            ops.push(Op::Extra(a[i - 1]));
            i -= 1;
        } else {
            ops.push(Op::Missing(b[j - 1]));
            j -= 1;
        }
    }
    ops.reverse();
    ops
}

/// The number of edits (a swap counts as one).
pub fn distance(typed: &str, target: &str) -> usize {
    let a: Vec<char> = typed.chars().collect();
    let b: Vec<char> = target.chars().collect();
    distance_table(&a, &b)[a.len()][b.len()]
}

/// `a[i-2..i]` is `b[j-2..j]` the other way round (and the two letters differ).
fn is_swap(a: &[char], b: &[char], i: usize, j: usize) -> bool {
    same_letter(a[i - 1], b[j - 2])
        && same_letter(a[i - 2], b[j - 1])
        && !same_letter(a[i - 1], a[i - 2])
}

/// `d[i][j]` is the distance between the first `i` letters of `a` and the first `j`
/// of `b`.
fn distance_table(a: &[char], b: &[char]) -> Vec<Vec<usize>> {
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(!same_letter(a[i - 1], b[j - 1]));
            let mut best = (d[i - 1][j] + 1) // extra letter
                .min(d[i][j - 1] + 1) // missing letter
                .min(d[i - 1][j - 1] + cost); // match or substitution
            if i > 1 && j > 1 && is_swap(a, b, i, j) {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d
}

/// Rebuilds the target from the ops (what applying them to the attempt gives).
pub fn apply(ops: &[Op]) -> String {
    let mut out = String::new();
    for op in ops {
        match *op {
            Op::Match { target, .. } | Op::Sub { target, .. } | Op::Missing(target) => {
                out.push(target)
            }
            Op::Extra(_) => {}
            Op::Swap { first, second } => {
                out.push(first);
                out.push(second);
            }
        }
    }
    out
}

/// Rebuilds the attempt from the ops.
pub fn typed_side(ops: &[Op]) -> String {
    let mut out = String::new();
    for op in ops {
        match *op {
            Op::Match { typed, .. } | Op::Sub { typed, .. } | Op::Extra(typed) => out.push(typed),
            Op::Missing(_) => {}
            Op::Swap { first, second } => {
                out.push(second);
                out.push(first);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The edits only, written compactly: `-m` missing m, `+l` extra l, `e>a` typed e
    /// for a, `ie<>ei`-style swaps as `ei~`.
    fn edits(typed: &str, target: &str) -> Vec<String> {
        align(typed, target)
            .into_iter()
            .filter_map(|op| match op {
                Op::Match { .. } => None,
                Op::Sub { typed, target } => Some(format!("{typed}>{target}")),
                Op::Extra(c) => Some(format!("+{c}")),
                Op::Missing(c) => Some(format!("-{c}")),
                Op::Swap { first, second } => Some(format!("{first}{second}~")),
            })
            .collect()
    }

    /// The golden tests from the spec: the classic misspellings and what went wrong.
    #[test]
    fn golden_misspellings() {
        let cases: &[(&str, &str, &[&str])] = &[
            ("seperate", "separate", &["e>a"]),
            ("definately", "definitely", &["a>i"]),
            ("recieve", "receive", &["ei~"]),
            ("beleive", "believe", &["ie~"]),
            ("wierd", "weird", &["ei~"]),
            ("accomodate", "accommodate", &["-m"]),
            ("embarass", "embarrass", &["-r"]),
            ("occurence", "occurrence", &["-r"]),
            ("untill", "until", &["+l"]),
            ("goverment", "government", &["-n"]),
            ("enviroment", "environment", &["-n"]),
            ("rythm", "rhythm", &["-h"]),
            ("tommorrow", "tomorrow", &["+m"]),
            ("wensday", "Wednesday", &["-d", "-e"]),
            ("febuary", "February", &["-r"]),
            ("color", "colour", &["-u"]),
            ("realize", "realise", &["z>s"]),
            ("analyze", "analyse", &["z>s"]),
            ("traveled", "travelled", &["-l"]),
            ("out line", "outline", &["+ "]),
            ("alot", "a lot", &["- "]),
            ("loose", "lose", &["+o"]),
        ];
        for (typed, target, want) in cases {
            assert_eq!(edits(typed, target), *want, "{typed} for {target}");
            assert_eq!(distance(typed, target), want.len(), "{typed} for {target}");
        }
    }

    #[test]
    fn case_and_curly_apostrophes_are_not_edits() {
        assert!(edits("wednesday", "Wednesday").is_empty());
        assert!(edits("it\u{2019}s", "it's").is_empty());
    }

    #[test]
    fn empty_sides() {
        assert_eq!(edits("", "ab"), ["-a", "-b"]);
        assert_eq!(edits("ab", ""), ["+a", "+b"]);
        assert!(align("", "").is_empty());
    }

    #[test]
    fn a_swap_of_two_equal_letters_is_no_swap() {
        // "ll" swapped is still "ll": that's a match, not an edit.
        assert!(edits("all", "all").is_empty());
    }

    proptest! {
        /// Applying the ops to the attempt gives the target, the ops still spell the
        /// attempt, and their number of edits is the distance.
        #[test]
        fn ops_turn_the_attempt_into_the_target(
            typed in "[a-e' ]{0,10}",
            target in "[a-e' ]{0,10}",
        ) {
            let ops = align(&typed, &target);
            prop_assert_eq!(apply(&ops), target.clone());
            prop_assert_eq!(typed_side(&ops), typed.clone());
            let edits = ops.iter().filter(|op| op.is_edit()).count();
            prop_assert_eq!(edits, distance(&typed, &target));
        }
    }
}
