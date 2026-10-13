//! Reading VarCon (`varcon.txt` from SCOWL): which spellings of a word are American,
//! British (-ise), and British -ize (Oxford), and how strongly.
//!
//! A line lists the spellings of one word, each with tags:
//!
//! ```text
//! A Cv DV: color / B C D: colour
//! A Z: organize / B: organise
//! A B. Z: learned / B Zv: learnt
//! ```
//!
//! A tag is a region letter (A American, B British -ise, Z British -ize, C Canadian,
//! D Australian) and a mark: none for the preferred spelling, `.` for an equal one,
//! `v` for a variant, `V` for a seldom-used one, `-` for a possible one, `x` for an
//! improper one. With no Z tags on a line, B stands for Z too. Only A, B and Z matter
//! here.

/// How a region uses a spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Preferred,
    /// `.`: as good as the preferred one.
    Equal,
    /// `v`, `V`, `-` or `x`: used, but not the region's choice.
    Variant(char),
}

impl Mark {
    fn parse(rest: &str) -> Option<Mark> {
        match rest {
            "" => Some(Mark::Preferred),
            "." => Some(Mark::Equal),
            "v" | "V" | "-" | "x" => rest.chars().next().map(Mark::Variant),
            _ => None,
        }
    }

    /// The stored form: `p`, `.` or the variant character.
    pub fn code(self) -> char {
        match self {
            Mark::Preferred => 'p',
            Mark::Equal => '.',
            Mark::Variant(c) => c,
        }
    }

    pub fn from_code(c: char) -> Option<Mark> {
        match c {
            'p' => Some(Mark::Preferred),
            '.' => Some(Mark::Equal),
            'v' | 'V' | '-' | 'x' => Some(Mark::Variant(c)),
            _ => None,
        }
    }

    /// Preferred or equal: a spelling the region would write.
    pub fn is_good(self) -> bool {
        matches!(self, Mark::Preferred | Mark::Equal)
    }
}

/// One spelling on a line, with how each region uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spelling {
    pub word: String,
    pub american: Option<Mark>,
    pub british: Option<Mark>,
    pub oxford: Option<Mark>,
}

/// Parses `varcon.txt`: every line, as its spellings. Comment and blank lines are
/// skipped; a line that doesn't parse is skipped too (and counted).
pub fn parse(text: &str) -> (Vec<Vec<Spelling>>, usize) {
    let mut lines = Vec::new();
    let mut skipped = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line) {
            Some(spellings) => lines.push(spellings),
            None => skipped += 1,
        }
    }
    (lines, skipped)
}

fn parse_line(line: &str) -> Option<Vec<Spelling>> {
    // `| <N>` and the like after the spellings are notes.
    let line = line.split(" | ").next()?;
    let mut spellings = Vec::new();
    let mut any_oxford = false;
    for part in line.split(" / ") {
        let (tags, word) = part.split_once(": ")?;
        let mut spelling = Spelling {
            word: word.trim().to_string(),
            american: None,
            british: None,
            oxford: None,
        };
        for tag in tags.split_whitespace() {
            let mut chars = tag.chars();
            let region = chars.next()?;
            // A bare number is a column (a sense) number: not a tag.
            if region.is_ascii_digit() {
                continue;
            }
            let mark = Mark::parse(chars.as_str())?;
            match region {
                'A' => spelling.american = Some(mark),
                'B' => spelling.british = Some(mark),
                'Z' => {
                    spelling.oxford = Some(mark);
                    any_oxford = true;
                }
                _ => {}
            }
        }
        spellings.push(spelling);
    }
    if !any_oxford {
        for s in &mut spellings {
            s.oxford = s.british;
        }
    }
    Some(spellings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Vec<Spelling> {
        let (lines, skipped) = parse(text);
        assert_eq!(skipped, 0);
        lines.into_iter().next().unwrap()
    }

    #[test]
    fn tags_and_marks() {
        let l = line("A Cv DV: color / B C D: colour");
        assert_eq!(l[0].word, "color");
        assert_eq!(l[0].american, Some(Mark::Preferred));
        assert_eq!(l[0].british, None);
        assert_eq!(l[1].british, Some(Mark::Preferred));
        assert_eq!(
            l[1].oxford,
            Some(Mark::Preferred),
            "no Z tags: B stands for Z"
        );
    }

    #[test]
    fn oxford_spelling_has_its_own_tags() {
        let l = line("A Z: organize / B: organise");
        assert_eq!(l[0].oxford, Some(Mark::Preferred));
        assert_eq!(l[1].oxford, None);
        let l = line("A B. Z: learned / B Zv: learnt");
        assert_eq!(l[0].british, Some(Mark::Equal));
        assert_eq!(l[1].oxford, Some(Mark::Variant('v')));
    }

    #[test]
    fn notes_and_column_numbers_are_ignored() {
        let l = line("A C D 1: program / B Dv 2: programme | <N>");
        assert_eq!(l[1].word, "programme");
        assert_eq!(l[1].british, Some(Mark::Preferred));
    }

    #[test]
    fn comments_are_skipped_and_bad_lines_counted() {
        let (lines, skipped) = parse("# color <verified> (level 10)\n\nnonsense line\n");
        assert!(lines.is_empty());
        assert_eq!(skipped, 1);
    }
}
