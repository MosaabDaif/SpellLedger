//! A phonetic key: words that sound alike get the same key (`fone` and `phone` are
//! both `FN`). Suggestions use it to break ties between candidates the same number of
//! edits away.
//!
//! These are Lawrence Philips' Metaphone rules for English, the core that his Double
//! Metaphone keeps; Double Metaphone adds a second key and rules for Slavic, Germanic,
//! Spanish and Italian names, which ranking English spellings doesn't need.
//!
//! The key uses `0` for "th" and `X` for "sh", as Metaphone does. Vowels count only at
//! the start (as `A`).

/// The key for `word`. Letters only, any case; anything else is ignored.
pub fn key(word: &str) -> String {
    let w: Vec<char> = word
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let at = |i: usize| w.get(i).copied();
    let is_vowel = |c: Option<char>| matches!(c, Some('A' | 'E' | 'I' | 'O' | 'U'));
    let front = |c: Option<char>| matches!(c, Some('E' | 'I' | 'Y'));

    // Silent first letters: knight, gnome, pneumonia, write, aesthetic.
    let mut i = match (at(0), at(1)) {
        (Some('K' | 'G' | 'P'), Some('N')) | (Some('W'), Some('R')) | (Some('A'), Some('E')) => 1,
        _ => 0,
    };
    let mut out = String::new();
    if i == 0 {
        match at(0) {
            Some('X') => {
                out.push('S');
                i = 1;
            }
            // which, white: just W.
            Some('W') if at(1) == Some('H') => {
                out.push('W');
                i = 2;
            }
            c if is_vowel(c) => {
                out.push('A');
                i = 1;
            }
            _ => {}
        }
    }
    while i < w.len() {
        let c = w[i];
        // A doubled letter sounds once (but not cc: accident).
        if i > 0 && w[i - 1] == c && c != 'C' {
            i += 1;
            continue;
        }
        let (prev, next, after) = (i.checked_sub(1).and_then(at), at(i + 1), at(i + 2));
        match c {
            'A' | 'E' | 'I' | 'O' | 'U' => {}
            // Silent after m at the end: thumb, climb.
            'B' if prev == Some('M') && next.is_none() => {}
            'B' => out.push('B'),
            'C' if next == Some('I') && after == Some('A') => out.push('X'),
            'C' if next == Some('H') => {
                // school: K; church: X.
                out.push(if prev == Some('S') { 'K' } else { 'X' });
                i += 1;
            }
            'C' if front(next) => {
                // science: the c is silent after s.
                if prev != Some('S') {
                    out.push('S');
                }
            }
            'C' => out.push('K'),
            'D' if next == Some('G') && front(after) => {
                out.push('J');
                i += 1;
            }
            'D' => out.push('T'),
            // gh: K before a vowel (aghast); otherwise silent (night, though). Tough's F
            // is lost, as in Metaphone: English spells it both ways.
            'G' if next == Some('H') => {
                if is_vowel(after) {
                    out.push('K');
                }
                i += 1;
            }
            // gnome (start handled), sign: silent before n at the end.
            'G' if next == Some('N')
                && (after.is_none() || (after == Some('E') && at(i + 3) == Some('D'))) => {}
            'G' if front(next) => out.push('J'),
            'G' => out.push('K'),
            // h sounds only before a vowel, and not after c, g, p, s, t (handled there).
            'H' if is_vowel(next) && !matches!(prev, Some('C' | 'G' | 'P' | 'S' | 'T')) => {
                out.push('H')
            }
            'H' => {}
            'K' if prev == Some('C') => {}
            'P' if next == Some('H') => {
                out.push('F');
                i += 1;
            }
            'Q' => out.push('K'),
            'S' if next == Some('H') => {
                out.push('X');
                i += 1;
            }
            'S' if next == Some('I') && matches!(after, Some('O' | 'A')) => out.push('X'),
            'T' if next == Some('I') && matches!(after, Some('O' | 'A')) => out.push('X'),
            'T' if next == Some('H') => {
                out.push('0');
                i += 1;
            }
            // watch: the t is silent before ch.
            'T' if next == Some('C') && after == Some('H') => {}
            'V' => out.push('F'),
            'W' | 'Y' if is_vowel(next) => out.push(c),
            'W' | 'Y' => {}
            'X' => out.push_str("KS"),
            'Z' => out.push('S'),
            other => out.push(other),
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misspellings_sound_like_their_words() {
        for (typed, word) in [
            ("fone", "phone"),
            ("rythm", "rhythm"),
            ("wierd", "weird"),
            ("seperate", "separate"),
            ("definately", "definitely"),
            ("recieve", "receive"),
            ("nite", "night"),
            ("tommorrow", "tomorrow"),
            ("accomodate", "accommodate"),
        ] {
            assert_eq!(key(typed), key(word), "{typed} / {word}");
        }
    }

    #[test]
    fn different_sounds_differ() {
        assert_ne!(key("wield"), key("weird"));
        assert_ne!(key("lose"), key("loft"));
        assert_eq!(key("thumb"), "0M");
        assert_eq!(key("church"), "XRX");
        assert_eq!(key("school"), "SKL");
        assert_eq!(key("knight"), "NT");
        assert_eq!(key("Xavier"), "SFR");
        assert_eq!(key("which"), "WX");
        assert_eq!(key(""), "");
    }
}
