//! Reading Open English WordNet (the WN-LMF XML release) for definitions.
//!
//! ```xml
//! <LexicalEntry id="oewn-outline-n">
//!   <Lemma writtenForm="outline" partOfSpeech="n"/>
//!   <Sense id="…" synset="oewn-08630343-n"/>
//! </LexicalEntry>
//! …
//! <Synset id="oewn-08630343-n" partOfSpeech="n">
//!   <Definition>the line that appears to bound an object</Definition>
//!   <Example>…</Example>
//! </Synset>
//! ```
//!
//! Entries come first and synsets after, so a word's senses are joined to their
//! definitions at the end. An entry lists its senses most common first.
//!
//! Two traps: the file points at a remote DTD, which is never fetched; and quick-xml
//! hands an entity such as `&quot;` over as a separate event, so a definition's text
//! is collected piece by piece until its end tag.

use std::collections::HashMap;
use std::io::BufRead;

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

/// One sense of a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sense {
    pub lemma: String,
    /// `noun`, `verb`, `adjective` or `adverb`.
    pub pos: &'static str,
    /// 0 for the entry's first (most common) sense.
    pub rank: u32,
    pub definition: String,
    pub example: Option<String>,
}

struct Entry {
    lemma: String,
    pos: &'static str,
    synsets: Vec<String>,
}

#[derive(Default)]
struct Synset {
    definition: String,
    examples: Vec<String>,
}

/// What text is being collected.
enum Collecting {
    Nothing,
    Definition(String),
    Example(String),
}

pub fn parse(input: impl BufRead) -> Result<Vec<Sense>, quick_xml::Error> {
    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut entry: Option<Entry> = None;
    let mut synsets: HashMap<String, Synset> = HashMap::new();
    let mut synset: Option<(String, Synset)> = None;
    let mut collecting = Collecting::Nothing;

    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                "LexicalEntry" => {
                    entry = Some(Entry {
                        lemma: String::new(),
                        pos: "",
                        synsets: Vec::new(),
                    })
                }
                "Lemma" => {
                    if let Some(entry) = &mut entry {
                        entry.lemma = attribute(&e, "writtenForm").unwrap_or_default();
                        entry.pos = pos_name(&attribute(&e, "partOfSpeech").unwrap_or_default());
                    }
                }
                "Sense" => {
                    if let (Some(entry), Some(id)) = (&mut entry, attribute(&e, "synset")) {
                        entry.synsets.push(id);
                    }
                }
                "Synset" => {
                    synset = attribute(&e, "id").map(|id| (id, Synset::default()));
                }
                "Definition" if synset.is_some() => {
                    collecting = Collecting::Definition(String::new())
                }
                "Example" if synset.is_some() => collecting = Collecting::Example(String::new()),
                _ => {}
            },
            Event::Text(t) => push_text(&mut collecting, &t.xml10_content()),
            Event::GeneralRef(r) => push_text(&mut collecting, &resolve(&r)),
            Event::End(e) => match e.name().as_ref() {
                "LexicalEntry" => entries.extend(entry.take()),
                "Definition" | "Example" => {
                    if let Some((_, s)) = &mut synset {
                        match std::mem::replace(&mut collecting, Collecting::Nothing) {
                            Collecting::Definition(text) => s.definition = tidy(&text),
                            Collecting::Example(text) => s.examples.push(tidy(&text)),
                            Collecting::Nothing => {}
                        }
                    }
                }
                "Synset" => {
                    if let Some((id, s)) = synset.take() {
                        synsets.insert(id, s);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }

    let mut senses = Vec::new();
    for entry in entries {
        for (rank, id) in entry.synsets.iter().enumerate() {
            let Some(s) = synsets.get(id) else { continue };
            if s.definition.is_empty() {
                continue;
            }
            senses.push(Sense {
                lemma: entry.lemma.clone(),
                pos: entry.pos,
                rank: rank as u32,
                definition: s.definition.clone(),
                example: s.examples.first().cloned(),
            });
        }
    }
    Ok(senses)
}

fn attribute(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| {
            a.normalized_value(XmlVersion::Implicit1_0)
                .ok()
                .map(|v| v.into_owned())
        })
}

fn push_text(collecting: &mut Collecting, text: &str) {
    match collecting {
        Collecting::Definition(s) | Collecting::Example(s) => s.push_str(text),
        Collecting::Nothing => {}
    }
}

/// `&quot;` → `"`, `&#233;` → `é`. Anything else is kept as written.
fn resolve(r: &BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    let name = r.xml10_content();
    match resolve_predefined_entity(&name) {
        Some(s) => s.to_string(),
        None => format!("&{name};"),
    }
}

/// One line, single spaces.
fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn pos_name(code: &str) -> &'static str {
    match code {
        "n" => "noun",
        "v" => "verb",
        "a" | "s" => "adjective",
        "r" => "adverb",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE LexicalResource SYSTEM "http://globalwordnet.github.io/schemas/WN-LMF-1.3.dtd">
<LexicalResource>
  <Lexicon id="oewn" label="Open English Wordnet" language="en" version="2025">
    <LexicalEntry id="oewn-outline-n">
      <Lemma writtenForm="outline" partOfSpeech="n">
        <Pronunciation>ˈaʊtlaɪn</Pronunciation>
      </Lemma>
      <Sense id="s1" synset="oewn-1-n"/>
      <Sense id="s2" synset="oewn-2-n"/>
    </LexicalEntry>
    <LexicalEntry id="oewn-ap-hood-n">
      <Lemma writtenForm="&apos;hood" partOfSpeech="n"/>
      <Sense id="s3" synset="oewn-3-n"/>
    </LexicalEntry>
    <Synset id="oewn-1-n" partOfSpeech="n">
      <Definition>the line that appears to bound an object</Definition>
      <Example>the outline of the hills</Example>
    </Synset>
    <Synset id="oewn-2-n" partOfSpeech="n">
      <Definition>a sketch of the main points</Definition>
    </Synset>
    <Synset id="oewn-3-n" partOfSpeech="n">
      <Definition>a "neighborhood" &quot;in&quot; slang &amp; caf&#233; talk</Definition>
    </Synset>
  </Lexicon>
</LexicalResource>"#;

    fn senses() -> Vec<Sense> {
        parse(XML.as_bytes()).unwrap()
    }

    #[test]
    fn senses_join_their_definitions_in_order() {
        let s = senses();
        assert_eq!(s[0].lemma, "outline");
        assert_eq!(s[0].pos, "noun");
        assert_eq!(s[0].rank, 0);
        assert_eq!(s[0].definition, "the line that appears to bound an object");
        assert_eq!(s[0].example.as_deref(), Some("the outline of the hills"));
        assert_eq!(s[1].rank, 1);
        assert_eq!(s[1].example, None);
    }

    #[test]
    fn entities_dont_cut_a_definition_short() {
        let s = senses();
        assert_eq!(s[2].lemma, "'hood", "an entity in an attribute");
        assert_eq!(
            s[2].definition,
            r#"a "neighborhood" "in" slang & café talk"#
        );
    }
}
