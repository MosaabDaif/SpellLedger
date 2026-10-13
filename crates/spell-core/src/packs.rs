//! The built-in packs: plain text files in `crates/spell-core/packs/`, compiled in.
//!
//! A file is blocks separated by blank lines; each block is `key: value` lines, and
//! `#` starts a comment line. The first block names the pack:
//!
//! ```text
//! pack: our-re
//! title: -our and -re
//! rule: Prose is British: colour, centre …
//!
//! word: colour
//! syllables: col·our
//! pos: noun
//! definition: what something looks like because of the light it reflects
//! example: She painted the door a bright colour.
//! tip: British -our: colour, not color.
//! us: color
//! tags: our-re
//! ```
//!
//! A word in several packs is written in full once; later packs list it with just
//! `word:` (and any extra `tags:`), and it gains their pack tags. Every word carries
//! its own packs as tags, plus feature tags (`unstressed`, `double`, `silent` …) that
//! the classifier reads.

/// The pack files, in the order new words are introduced.
const FILES: &[(&str, &str)] = &[
    ("our-re", include_str!("../packs/01-our-re.pack")),
    ("ise-yse", include_str!("../packs/02-ise-yse.pack")),
    ("double-l", include_str!("../packs/03-double-l.pack")),
    ("noun-verb", include_str!("../packs/04-noun-verb.pack")),
    (
        "british-oneoffs",
        include_str!("../packs/05-british-oneoffs.pack"),
    ),
    ("suffix", include_str!("../packs/06-suffix.pack")),
    ("ie-ei-y-i", include_str!("../packs/07-ie-ei-y-i.pack")),
    ("unstressed", include_str!("../packs/08-unstressed.pack")),
    (
        "double-consonants",
        include_str!("../packs/09-double-consonants.pack"),
    ),
    ("homophones", include_str!("../packs/10-homophones.pack")),
    ("everyday", include_str!("../packs/11-everyday.pack")),
    (
        "double-silent",
        include_str!("../packs/12-double-silent.pack"),
    ),
    ("work-study", include_str!("../packs/13-work-study.pack")),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    /// What `:practice <slug>` takes.
    pub slug: String,
    pub title: String,
    /// The rule card, shown before drilling the pack.
    pub rule: String,
    /// Its words' headwords, in order.
    pub words: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackWord {
    pub headword: String,
    pub syllables: String,
    pub pos: String,
    pub definition: String,
    pub example: String,
    pub tip: String,
    pub us_form: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    pub packs: Vec<Pack>,
    /// Every word once, in the order it first appears.
    pub words: Vec<PackWord>,
}

impl Library {
    pub fn word(&self, headword: &str) -> Option<&PackWord> {
        self.words.iter().find(|w| w.headword == headword)
    }

    pub fn pack(&self, slug: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.slug == slug)
    }
}

/// The built-in packs. They're checked by tests, so a malformed file can't ship.
pub fn library() -> Library {
    let texts: Vec<&str> = FILES.iter().map(|(_, text)| *text).collect();
    parse(&texts).expect("the built-in packs parse (a test checks this)")
}

/// A fingerprint of the pack files: when it changes, the ledger's copy of the
/// built-in words is updated (FNV-1a over the files' bytes).
pub fn version() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (_, text) in FILES {
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

pub fn parse(texts: &[&str]) -> Result<Library, String> {
    let mut library = Library::default();
    for text in texts {
        let mut blocks = blocks(text);
        let header = blocks.next().ok_or("an empty pack file")?;
        let slug = field(&header, "pack").ok_or("a pack file must start with `pack:`")?;
        let mut pack = Pack {
            slug: slug.clone(),
            title: field(&header, "title").ok_or(format!("{slug}: no title"))?,
            rule: field(&header, "rule").ok_or(format!("{slug}: no rule"))?,
            words: Vec::new(),
        };
        for block in blocks {
            let headword =
                field(&block, "word").ok_or(format!("{slug}: a block without `word:`"))?;
            let tags: Vec<String> = field(&block, "tags")
                .map(|t| t.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default();
            let index = match library.words.iter().position(|w| w.headword == headword) {
                Some(i) => i,
                None => {
                    let get = |key: &str| {
                        field(&block, key).ok_or(format!("{slug}: {headword} has no `{key}:`"))
                    };
                    library.words.push(PackWord {
                        headword: headword.clone(),
                        syllables: get("syllables")?,
                        pos: get("pos")?,
                        definition: get("definition")?,
                        example: get("example")?,
                        tip: get("tip")?,
                        us_form: field(&block, "us"),
                        tags: Vec::new(),
                    });
                    library.words.len() - 1
                }
            };
            let word = &mut library.words[index];
            for tag in std::iter::once(slug.clone()).chain(tags) {
                if !word.tags.contains(&tag) {
                    word.tags.push(tag);
                }
            }
            if !pack.words.contains(&headword) {
                pack.words.push(headword);
            }
        }
        library.packs.push(pack);
    }
    Ok(library)
}

/// The blocks of a file: groups of non-comment lines between blank lines.
fn blocks(text: &str) -> impl Iterator<Item = Vec<(String, String)>> + '_ {
    text.split("\n\n").filter_map(|block| {
        let lines: Vec<(String, String)> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let (key, value) = l.split_once(':')?;
                Some((key.trim().to_string(), value.trim().to_string()))
            })
            .collect();
        (!lines.is_empty()).then_some(lines)
    })
}

fn field(block: &[(String, String)], key: &str) -> Option<String> {
    block
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_packs_parse() {
        let library = library();
        assert_eq!(library.packs.len(), FILES.len());
        for ((slug, _), pack) in FILES.iter().zip(&library.packs) {
            assert_eq!(*slug, pack.slug, "the file list and the file agree");
            assert!(!pack.words.is_empty(), "{slug} has words");
        }
    }

    /// The spec's rules for pack words: every field filled, syllables that spell the
    /// word, an example sentence that contains it (for the cloze), and British
    /// spelling in the US form's place.
    #[test]
    fn every_word_is_complete_and_consistent() {
        let mut leaks = Vec::new();
        for w in library().words {
            let joined: String = w.syllables.chars().filter(|&c| c != '·').collect();
            assert_eq!(
                joined, w.headword,
                "{}: syllables spell the word",
                w.headword
            );
            let example = w.example.to_lowercase();
            assert!(
                contains_word(&example, &w.headword.to_lowercase()),
                "{}: the example must contain it: {}",
                w.headword,
                w.example
            );
            // The Recall card shows the definition before I answer, so it mustn't
            // give the word away.
            // Not even inside another word: "centimetres" would spell metre's -re.
            if crate::cloze::gives_away(&w.definition, &w.headword) {
                leaks.push(format!("{}: {}", w.headword, w.definition));
            }
            // The Recall sentence gaps the word; the rest of it mustn't spell it either
            // ("travelling" elsewhere in traveller's sentence).
            let gapped = crate::cloze::cloze(&w.example, &w.headword).unwrap_or_default();
            if crate::cloze::gives_away(&gapped, &w.headword) {
                leaks.push(format!("{} (sentence): {gapped}", w.headword));
            }
            if let Some(us) = &w.us_form {
                assert_ne!(us, &w.headword, "{}: us form differs", w.headword);
            }
        }
        assert!(
            leaks.is_empty(),
            "definitions and sentences that give the spelling away: {leaks:#?}"
        );
    }

    #[test]
    fn the_spec_word_lists_are_all_there() {
        let library = library();
        let everyday = library.pack("everyday").unwrap();
        assert_eq!(everyday.words.len(), 40);
        assert_eq!(library.pack("double-silent").unwrap().words.len(), 21);
        assert_eq!(library.pack("work-study").unwrap().words.len(), 40);
        for slug in [
            "our-re",
            "ise-yse",
            "double-l",
            "suffix",
            "ie-ei-y-i",
            "unstressed",
        ] {
            let n = library.pack(slug).unwrap().words.len();
            assert!((15..=20).contains(&n), "{slug} has {n} words");
        }
    }

    #[test]
    fn a_word_in_two_packs_is_stored_once_with_both_tags() {
        let library = library();
        let receive = library.word("receive").unwrap();
        assert!(receive.tags.contains(&"ie-ei-y-i".to_string()));
        assert!(receive.tags.contains(&"everyday".to_string()));
        assert_eq!(
            library
                .words
                .iter()
                .filter(|w| w.headword == "receive")
                .count(),
            1
        );
    }

    #[test]
    fn parse_errors_name_the_problem() {
        assert_eq!(
            parse(&["word: x"]).unwrap_err(),
            "a pack file must start with `pack:`"
        );
        let err = parse(&["pack: p\ntitle: t\nrule: r\n\nword: cat\npos: noun"]).unwrap_err();
        assert_eq!(err, "p: cat has no `syllables:`");
    }

    #[test]
    fn the_version_is_stable() {
        assert_eq!(version(), version());
        assert_eq!(version().len(), 16);
    }

    /// `word` appears in `text` as a whole word (or phrase).
    fn contains_word(text: &str, word: &str) -> bool {
        text.match_indices(word).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + word.len()..].chars().next();
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            edge(before) && edge(after)
        })
    }
}
