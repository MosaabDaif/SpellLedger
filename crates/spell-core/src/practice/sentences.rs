//! Which sentence a card shows, so I meet a word in different contexts.
//!
//! The sentences, in order:
//! 1. mine, always first: the one I captured it with (`spell add -c`), then up to two
//!    more from capturing it again;
//! 2. a built-in word's own example;
//! 3. up to 3 from `lex.db`: Tatoeba first, then Leipzig news;
//! 4. WordNet's example, only when there's nothing else.
//!
//! Each must contain the word where the card can gap it, and none I've hidden with `gx`
//! (kept in `ledger.db`, so a rebuilt `lex.db` can't bring them back). The card shows
//! them in turn, one per review: the first review the first, and so on round again.

use std::collections::HashSet;

use jiff::Timestamp;
use rusqlite::{Connection, params};

use super::card::Card;
use crate::cloze;
use crate::lex::Lexicon;

/// The card's sentences, best first.
pub fn for_card(card: &Card, lex: Option<&Lexicon>, hidden: &HashSet<String>) -> Vec<String> {
    let mine: Vec<&str> = card
        .captured_sentence
        .iter()
        .chain(&card.my_sentences)
        .map(String::as_str)
        .collect();
    sentences(&card.headword, &mine, card.example.as_deref(), lex, hidden)
}

/// The sentence a word's card would show first, before it's saved: the learning list
/// shows it so I can see each word will have a good one.
pub fn preview(headword: &str, mine: Option<&str>, lex: Option<&Lexicon>) -> Option<String> {
    let mine: Vec<&str> = mine.into_iter().collect();
    sentences(headword, &mine, None, lex, &HashSet::new())
        .into_iter()
        .next()
}

/// The sentences for `word` in the order above.
fn sentences(
    word: &str,
    mine: &[&str],
    example: Option<&str>,
    lex: Option<&Lexicon>,
    hidden: &HashSet<String>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |text: &str, theirs: bool| {
        if fits(text, word, theirs) && !hidden.contains(text) && !out.iter().any(|s| s == text) {
            out.push(text.to_string());
        }
    };
    // Mine and the hand-written ones are trusted: a homophone pack's example may use
    // practice and practise side by side on purpose.
    for text in mine {
        push(text, false);
    }
    if let Some(example) = example {
        push(example, false);
    }
    if let Some(lex) = lex {
        for sentence in lex.sentences(word) {
            push(&sentence, true);
        }
    }
    if out.is_empty()
        && let Some(example) = lex.and_then(|l| l.sense(word)).and_then(|s| s.example)
        && fits(&example, word, true)
        && !hidden.contains(&example)
    {
        out.push(example);
    }
    out
}

/// The card can gap the word in `text`. A sentence from a dictionary or corpus must
/// also not give it away once gapped: "She was meticulous, working meticulously"
/// would leave "meticulously" on show.
fn fits(text: &str, word: &str, theirs: bool) -> bool {
    match cloze::cloze(text, word) {
        Some(gapped) => !theirs || !cloze::gives_away(&gapped, word),
        None => false,
    }
}

/// The one to show now: they take turns, one per review.
pub fn pick(sentences: &[String], reps: u32) -> Option<&str> {
    (!sentences.is_empty()).then(|| sentences[reps as usize % sentences.len()].as_str())
}

/// `gx`: never show this sentence for this word again.
pub fn hide(conn: &Connection, word_id: i64, text: &str, now: Timestamp) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO hidden_sentences (word_id, text, hidden_at) VALUES (?1, ?2, ?3)",
        params![word_id, text, now.as_second()],
    )?;
    Ok(())
}

/// The sentences I've hidden for a word.
pub fn hidden(conn: &Connection, word_id: i64) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare_cached("SELECT text FROM hidden_sentences WHERE word_id = ?1")?;
    stmt.query_map([word_id], |r| r.get(0))?.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use crate::practice::card;

    fn card_with(captured: Option<&str>, example: Option<&str>) -> (Ledger, Card) {
        let ledger = Ledger::open_in_memory().unwrap();
        ledger
            .conn()
            .execute(
                "INSERT INTO words (headword, example, captured_sentence, origin, created_at)
                 VALUES ('resilient', ?1, ?2, 'capture', 0)",
                params![example, captured],
            )
            .unwrap();
        let id = ledger.conn().last_insert_rowid();
        ledger
            .conn()
            .execute("INSERT INTO cards (word_id) VALUES (?1)", [id])
            .unwrap();
        let card = card::load(ledger.conn(), id).unwrap().unwrap();
        (ledger, card)
    }

    #[test]
    fn my_sentence_comes_first_and_they_take_turns() {
        let (_l, card) = card_with(
            Some("She proved resilient after the long illness last year."),
            Some("Children are often more resilient than their parents think."),
        );
        let list = for_card(&card, None, &HashSet::new());
        assert_eq!(list.len(), 2);
        assert!(list[0].starts_with("She proved"), "mine first");
        assert_eq!(pick(&list, 0), Some(list[0].as_str()));
        assert_eq!(pick(&list, 1), Some(list[1].as_str()));
        assert_eq!(pick(&list, 2), Some(list[0].as_str()), "round again");
    }

    #[test]
    fn hidden_and_ungappable_sentences_are_left_out() {
        let (ledger, card) = card_with(
            Some("Nothing in here contains the word at all, sadly."),
            Some("Children are often more resilient than their parents think."),
        );
        assert_eq!(
            for_card(&card, None, &HashSet::new()).len(),
            1,
            "mine can't be gapped"
        );
        hide(
            ledger.conn(),
            card.word_id,
            card.example.as_deref().unwrap(),
            Timestamp::UNIX_EPOCH,
        )
        .unwrap();
        let hidden = hidden(ledger.conn(), card.word_id).unwrap();
        assert!(for_card(&card, None, &hidden).is_empty());
        assert_eq!(pick(&[], 3), None);
    }

    #[test]
    fn a_sentence_from_the_corpus_must_not_give_the_word_away() {
        let (_l, card) = card_with(None, None);
        assert!(fits("She was resilient and coped well.", "resilient", true));
        assert!(!fits(
            "She was resilient, and her resilience showed.",
            "resilient",
            true
        ));
        assert!(
            fits(
                "She was resilient, and her resilience showed.",
                "resilient",
                false
            ),
            "mine is trusted"
        );
        assert!(for_card(&card, None, &HashSet::new()).is_empty());
    }
}
