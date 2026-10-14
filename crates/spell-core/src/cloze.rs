//! Hiding a word: the gapped sentence on a Recall card, and the masked definition that
//! `K` shows before I answer.
//!
//! - The gap is one underscore per letter, and only letters count: "a lot" and "alot"
//!   both get `____`, so the gap never tells me whether it's one word or two.
//! - The whole token goes, ignoring case, including a regular ending:
//!   "Accommodated" in a sentence is gapped completely for `accommodate`, never as
//!   `___________d`.

/// The number of letters in a word, the "7 letters" on the card front.
pub fn letters(word: &str) -> usize {
    word.chars().filter(|c| c.is_alphabetic()).count()
}

/// The gap for a word: one underscore per letter.
pub fn gap(word: &str) -> String {
    "_".repeat(letters(word))
}

/// The sentence with the word gapped, or `None` if the word isn't in it (the card
/// then shows no sentence rather than giving the word away).
pub fn cloze(sentence: &str, word: &str) -> Option<String> {
    let masked = mask(sentence, word, &gap(word));
    (masked != sentence).then_some(masked)
}

/// Every occurrence of the word, or a regular form of it, replaced by `with`.
pub fn mask(text: &str, word: &str, with: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = text.chars().map(fold).collect();
    let forms: Vec<Vec<char>> = forms(word).iter().map(|f| f.chars().collect()).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let starts_token = i == 0 || !is_word_char(chars[i - 1]);
        let matched = starts_token
            .then(|| {
                forms.iter().map(Vec::len).find(|&n| {
                    i + n <= chars.len()
                        && forms
                            .iter()
                            .any(|f| f.len() == n && lower[i..i + n] == f[..])
                        && chars.get(i + n).is_none_or(|&c| !is_word_char(c))
                })
            })
            .flatten();
        match matched {
            Some(n) => {
                out.push_str(with);
                i += n;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// The word and its regular forms, lower-case, longest first so "accommodated" wins
/// over "accommodate".
pub fn forms(word: &str) -> Vec<String> {
    let w: String = word.chars().map(fold).collect();
    let mut forms = vec![
        format!("{w}s"),
        format!("{w}es"),
        format!("{w}d"),
        format!("{w}ed"),
        format!("{w}ing"),
        format!("{w}'s"),
        w.clone(),
    ];
    // Dropping a final e: arrange → arranging. A final y: carry → carries, carried.
    if let Some(stem) = w.strip_suffix('e') {
        forms.push(format!("{stem}ing"));
    }
    if let Some(stem) = w.strip_suffix('y') {
        forms.push(format!("{stem}ies"));
        forms.push(format!("{stem}ied"));
    }
    forms.sort_by_key(|f| std::cmp::Reverse(f.chars().count()));
    forms
}

/// Whether `text` gives the spelling of `word` away even after masking: it contains
/// the word's stem (the word less its last two letters, at least four), as
/// "travelling" does for traveller and "centimetres" for metre.
pub fn gives_away(text: &str, word: &str) -> bool {
    text.chars()
        .map(fold)
        .collect::<String>()
        .contains(&stem(word))
}

/// `text` with every word that contains `word`'s stem replaced by `____`:
/// "the outlined shape" → "the ____ shape" for outline.
pub fn mask_stem(text: &str, word: &str) -> String {
    let stem = stem(word);
    let mut out = String::new();
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        if token.chars().map(fold).collect::<String>().contains(&stem) {
            out.push_str("____");
        } else {
            out.push_str(token);
        }
        token.clear();
    };
    for c in text.chars() {
        if is_word_char(c) {
            token.push(c);
        } else {
            flush(&mut token, &mut out);
            out.push(c);
        }
    }
    flush(&mut token, &mut out);
    out
}

/// The word less its last two letters, but at least four letters: what's left
/// recognisable in its other forms (travell- in travelling, metr- in centimetres).
fn stem(word: &str) -> String {
    let lower: String = word.chars().map(fold).collect();
    let n = lower.chars().count();
    lower.chars().take(n.saturating_sub(2).max(4)).collect()
}

/// Lower-case, with a curly apostrophe read as a straight one.
fn fold(c: char) -> char {
    match c {
        '\u{2019}' | '\u{2018}' => '\'',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Letters and apostrophes are inside a word; everything else ends it.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_ignore_spaces_and_apostrophes() {
        assert_eq!(letters("outline"), 7);
        assert_eq!(letters("a lot"), 4);
        assert_eq!(letters("it's"), 3);
        assert_eq!(gap("a lot"), gap("alot"));
    }

    #[test]
    fn the_word_is_gapped() {
        assert_eq!(
            cloze("She sketched an outline of the essay.", "outline").unwrap(),
            "She sketched an _______ of the essay."
        );
    }

    #[test]
    fn capitals_and_endings_are_gapped_whole() {
        assert_eq!(
            cloze("Accommodated guests eat first.", "accommodate").unwrap(),
            "___________ guests eat first."
        );
        assert_eq!(
            cloze("We were arranging it.", "arrange").unwrap(),
            "We were _______ it."
        );
        assert_eq!(cloze("She carries it.", "carry").unwrap(), "She _____ it.");
    }

    #[test]
    fn only_whole_tokens_are_gapped() {
        assert_eq!(
            cloze("The lines are straight.", "line"),
            Some("The ____ are straight.".into())
        );
        assert_eq!(
            cloze("An outline.", "line"),
            None,
            "not inside another word"
        );
    }

    #[test]
    fn phrases_and_apostrophes() {
        assert_eq!(
            cloze("I liked it a lot.", "a lot").unwrap(),
            "I liked it ____."
        );
        assert_eq!(cloze("It\u{2019}s late.", "it's").unwrap(), "___ late.");
        assert_eq!(cloze("Its colour faded.", "it's"), None);
    }

    #[test]
    fn a_stem_left_in_the_text_gives_the_word_away() {
        let gapped = cloze("The traveller was travelling light.", "traveller").unwrap();
        assert_eq!(gapped, "The _________ was travelling light.");
        assert!(
            gives_away(&gapped, "traveller"),
            "travelling spells the double l"
        );
        assert!(gives_away("equal to 100 centimetres", "metre"));
        assert!(!gives_away("someone on a journey", "traveller"));
    }

    #[test]
    fn mask_stem_gaps_every_form() {
        assert_eq!(
            mask_stem("an outlined shape; Outlines of hills", "outline"),
            "an ____ shape; ____ of hills"
        );
        assert_eq!(mask_stem("nothing here", "outline"), "nothing here");
    }

    #[test]
    fn every_occurrence_is_gapped() {
        assert_eq!(
            cloze("An ephemeral fame is an Ephemeral thing.", "ephemeral").unwrap(),
            "An _________ fame is an _________ thing."
        );
    }

    #[test]
    fn a_missing_word_gives_no_sentence() {
        assert_eq!(cloze("Nothing to see here.", "outline"), None);
    }
}
