//! The proof-marks view: my attempt above the right spelling, lined up column by
//! column, with a row of marks between them.
//!
//! ```text
//! s e p e r a t e     what I typed
//!       x             x wrong, - extra, ^ missing, <> swapped
//! s e p a r a t e     the right spelling
//! ```
//!
//! The mark row carries the meaning without colour (or strike-through, which some
//! terminals don't draw), so the view reads the same everywhere.

use crate::align::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Same,
    Wrong,
    Extra,
    Missing,
    /// The left and right halves of a swapped pair.
    SwapLeft,
    SwapRight,
}

impl Mark {
    /// The character in the mark row.
    pub fn symbol(self) -> char {
        match self {
            Mark::Same => ' ',
            Mark::Wrong => 'x',
            Mark::Extra => '-',
            Mark::Missing => '^',
            Mark::SwapLeft => '<',
            Mark::SwapRight => '>',
        }
    }
}

/// One column: a letter I typed (or a gap), the right letter (or a gap), and the mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub typed: Option<char>,
    pub target: Option<char>,
    pub mark: Mark,
}

/// The columns for a set of ops.
pub fn columns(ops: &[Op]) -> Vec<Column> {
    let col = |typed, target, mark| Column {
        typed,
        target,
        mark,
    };
    let mut out = Vec::new();
    for op in ops {
        match *op {
            Op::Match { typed, target } => out.push(col(Some(typed), Some(target), Mark::Same)),
            Op::Sub { typed, target } => out.push(col(Some(typed), Some(target), Mark::Wrong)),
            Op::Extra(c) => out.push(col(Some(c), None, Mark::Extra)),
            Op::Missing(c) => out.push(col(None, Some(c), Mark::Missing)),
            Op::Swap { first, second } => {
                out.push(col(Some(second), Some(first), Mark::SwapLeft));
                out.push(col(Some(first), Some(second), Mark::SwapRight));
            }
        }
    }
    out
}

/// The three rows as plain text, one character per column (a gap is a space, and a
/// space in the word shows as `␣` so a word boundary is visible).
pub fn rows(columns: &[Column]) -> [String; 3] {
    let show = |c: Option<char>| match c {
        None => ' ',
        Some(' ') => '␣',
        Some(c) => c,
    };
    [
        columns.iter().map(|c| show(c.typed)).collect(),
        columns.iter().map(|c| c.mark.symbol()).collect(),
        columns.iter().map(|c| show(c.target)).collect(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::align;

    fn view(typed: &str, target: &str) -> [String; 3] {
        rows(&columns(&align(typed, target)))
    }

    #[test]
    fn a_wrong_vowel() {
        assert_eq!(
            view("seperate", "separate"),
            ["seperate", "   x    ", "separate"]
        );
    }

    #[test]
    fn a_missing_letter_leaves_a_gap() {
        assert_eq!(view("rythm", "rhythm"), ["r ythm", " ^    ", "rhythm"]);
    }

    #[test]
    fn an_extra_letter_has_no_partner() {
        assert_eq!(view("untill", "until"), ["untill", "     -", "until "]);
    }

    #[test]
    fn a_swap_is_marked_on_both_letters() {
        assert_eq!(
            view("recieve", "receive"),
            ["recieve", "   <>  ", "receive"]
        );
    }

    #[test]
    fn word_boundaries_show_the_space() {
        assert_eq!(
            view("out line", "outline"),
            ["out␣line", "   -    ", "out line"]
        );
        assert_eq!(view("alot", "a lot"), ["a lot", " ^   ", "a␣lot"]);
    }
}
