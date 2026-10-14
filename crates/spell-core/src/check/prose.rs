//! Which parts of a text are prose: the words the check pass looks at.
//!
//! Prose is British; code is not, and is left alone. Skipped:
//! - fenced code: a line starting with ```` ``` ```` or `~~~`, everything up to the
//!   next one, and both fences (a line that opens and closes on itself, such as
//!   ```` ```ls``` ````, is inline code, not a fence);
//! - `inline code` between backticks;
//! - URLs, email addresses and file paths: anything with `://`, `www.`, `@`, `/` or
//!   `\`, or starting with `~`;
//! - identifier-shaped tokens: camelCase, snake_case, dotted.paths, and kebab-case
//!   with three or more lower-case parts (`my-feature-branch`; it also skips prose
//!   such as `up-to-date`, a fair price for never flagging a branch name);
//! - ALL-CAPS (ASAP, NASA, and plurals such as APIs) and anything with a digit (2nd,
//!   10am).
//!
//! A two-part hyphenated word is prose, and each part is checked: `well-recieved`.

/// A word of prose: where it is (character columns) and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub line: usize,
    pub start: usize,
    /// Just past its last character.
    pub end: usize,
    pub text: String,
}

/// The prose words of `text`, in reading order.
pub fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    // The marker that opened the fence we're in: only the same marker closes it.
    let mut fenced: Option<&str> = None;
    for (n, line) in text.split('\n').enumerate() {
        let trimmed = line.trim_start();
        let fence = ["```", "~~~"]
            .into_iter()
            .find(|f| trimmed.starts_with(f) && !trimmed[f.len()..].contains(f));
        match (fence, fenced) {
            (Some(f), None) => {
                fenced = Some(f);
                continue;
            }
            (Some(f), Some(open)) if f == open => {
                fenced = None;
                continue;
            }
            _ => {}
        }
        if fenced.is_none() {
            line_words(n, line, &mut out);
        }
    }
    out
}

fn line_words(n: usize, line: &str, out: &mut Vec<Word>) {
    let chars: Vec<char> = line.trim_end_matches('\r').chars().collect();
    let code = inline_code(&chars);
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        if (start..i).any(|c| code[c]) {
            continue;
        }
        chunk_words(n, &chars, start, i, out);
    }
}

/// Which characters are inside backticks. A backtick with no partner is just a
/// character.
fn inline_code(chars: &[char]) -> Vec<bool> {
    let mut code = vec![false; chars.len()];
    let ticks: Vec<usize> = (0..chars.len()).filter(|&i| chars[i] == '`').collect();
    for pair in ticks.chunks(2) {
        if let [open, close] = pair {
            code[*open..=*close].fill(true);
        }
    }
    code
}

/// The words of one whitespace-separated chunk, `chars[start..end]`.
fn chunk_words(n: usize, chars: &[char], start: usize, end: usize, out: &mut Vec<Word>) {
    let chunk: String = chars[start..end].iter().collect();
    if ["://", "www.", "@", "/", "\\"]
        .iter()
        .any(|s| chunk.contains(s))
        || chunk.starts_with('~')
    {
        return;
    }
    // Trim the punctuation around it: quotes, brackets, a full stop.
    let is_inner = |c: char| c.is_alphanumeric();
    let Some(first) = (start..end).find(|&i| is_inner(chars[i])) else {
        return;
    };
    let last = (start..end)
        .rev()
        .find(|&i| is_inner(chars[i]))
        .expect("first exists");
    let core: String = chars[first..=last].iter().collect();
    if is_identifier(&core) {
        return;
    }
    // Words: runs of letters and inner apostrophes, split at hyphens and anything else.
    let mut i = first;
    while i <= last {
        if !chars[i].is_alphabetic() {
            i += 1;
            continue;
        }
        let word_start = i;
        while i <= last
            && (chars[i].is_alphabetic()
                || (is_apostrophe(chars[i]) && i < last && chars[i + 1].is_alphabetic()))
        {
            i += 1;
        }
        out.push(Word {
            line: n,
            start: word_start,
            end: i,
            text: chars[word_start..i].iter().collect(),
        });
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// Code-shaped: not prose to check.
fn is_identifier(core: &str) -> bool {
    let chars: Vec<char> = core.chars().collect();
    let letters = chars.iter().filter(|c| c.is_alphabetic()).count();
    let camel = chars
        .windows(2)
        .any(|w| w[0].is_lowercase() && w[1].is_uppercase());
    // ASAP, and APIs: capitals, with at most a plural s.
    let caps = core.strip_suffix('s').unwrap_or(core);
    // Two capitals at least: `Is`, `As` and `Us` at a sentence's start are words.
    let all_caps =
        letters >= 2 && caps.chars().count() >= 2 && caps.chars().all(|c| !c.is_lowercase());
    let kebab = core.split('-').count() >= 3 && !chars.iter().any(|c| c.is_uppercase());
    core.contains('_')
        || core.contains('.')
        || chars.iter().any(char::is_ascii_digit)
        || camel
        || all_caps
        || kebab
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<String> {
        words(text).into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn prose_words_with_their_places() {
        let got = words("I recieve it.\n  \"Colour\", she said");
        assert_eq!(
            got[1],
            Word {
                line: 0,
                start: 2,
                end: 9,
                text: "recieve".into()
            }
        );
        assert_eq!(
            got[3],
            Word {
                line: 1,
                start: 3,
                end: 9,
                text: "Colour".into()
            }
        );
        assert_eq!(
            texts("don't stop, it’s fine"),
            ["don't", "stop", "it’s", "fine"]
        );
        assert_eq!(texts("the dogs' bowls"), ["the", "dogs", "bowls"]);
        assert_eq!(
            texts("a well-recieved talk"),
            ["a", "well", "recieved", "talk"]
        );
    }

    #[test]
    fn code_and_addresses_are_skipped() {
        assert_eq!(texts("run `cargo bild` now"), ["run", "now"]);
        assert_eq!(texts("see\n```\nfn mian() {}\n```\ndone"), ["see", "done"]);
        assert_eq!(
            texts("at https://exmaple.com or www.exmaple.org"),
            ["at", "or"]
        );
        assert_eq!(texts("mail me@exmaple.com"), ["mail"]);
        assert_eq!(texts("in ~/projcts and src/mian.rs"), ["in", "and"]);
        assert_eq!(texts("call getUsrName or usr_name"), ["call", "or"]);
        assert_eq!(texts("on my-featur-branch today"), ["on", "today"]);
        assert_eq!(texts("ASAP on the 2nd at 10am"), ["on", "the", "at"]);
        assert_eq!(texts("see config.toml"), ["see"]);
        assert_eq!(texts("two PRs and APIs"), ["two", "and"]);
        assert_eq!(texts("Is it? Us too."), ["Is", "it", "Us", "too"]);
        assert_eq!(
            texts("```\ncode\n~~~\nskipped\n```\nafter teh"),
            ["after", "teh"],
            "only the opening marker closes a fence"
        );
        assert_eq!(texts("```ls``` then teh\nrest"), ["then", "teh", "rest"]);
    }

    #[test]
    fn a_lone_backtick_is_just_a_character() {
        assert_eq!(texts("it`s here"), ["it", "s", "here"]);
    }
}
