//! The practice screens: what's on them and how they're drawn. The flow between them
//! (saving answers, choosing the next card) is in `app/flow.rs`.
//!
//! ```text
//! Recall      noun · 7 letters / definition / gapped sentence / box
//! Study       the word in syllables, tip, sentence; Enter covers it → box
//! Retype      after a miss: proof marks and labels, then a box for the right spelling
//! Result      ✓, syllables, tip, mnemonic, the rating; Enter for the next card
//! Summary     after the batch: right first time, words to watch, due tomorrow
//! ```

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use spell_core::cloze;
use spell_core::grade::Verdict;
use spell_core::homophones;
use spell_core::labels::Label;
use spell_core::practice::{
    Card, Mode, Outcome, Selection, Session, Show, Showing, Summary, Unrated,
};
use spell_core::proof::{self, Mark};
use spell_core::scheduler::Rating;

use super::theme::Theme;

pub struct Practice {
    pub session: Session,
    /// The `sessions` row; `None` if it couldn't be written (practice still works,
    /// and the error is on the command line).
    pub session_id: Option<i64>,
    pub selection: Selection,
    pub screen: Screen,
}

impl Practice {
    pub fn new(selection: Selection) -> Practice {
        Practice {
            session: Session::new(),
            session_id: None,
            selection,
            screen: Screen::Empty,
        }
    }

    /// Whether the screen has an answer box (which takes the keys) or not.
    pub fn has_box(&self) -> bool {
        matches!(
            self.screen,
            Screen::Answer(_) | Screen::Retype { looking: false, .. }
        )
    }
}

/// A card on screen.
#[derive(Clone, Debug)]
pub struct Shown {
    pub card: Card,
    pub show: Show,
    pub mode: Mode,
    /// Characters of the word revealed by hints.
    pub hints: u32,
    /// Its example sentences, best first (see `spell_core::practice::sentences`).
    pub sentences: Vec<String>,
}

impl Shown {
    /// The sentence shown this time: they take turns, one per review.
    pub fn sentence(&self) -> Option<&str> {
        spell_core::practice::sentences::pick(&self.sentences, self.card.reps)
    }

    /// How many letters the hints have revealed (spaces and apostrophes don't count).
    pub fn hint_letters(&self) -> u32 {
        let shown: String = self
            .card
            .headword
            .chars()
            .take(self.hints as usize)
            .collect();
        cloze::letters(&shown) as u32
    }

    /// `hint: outl`: the letters hints have revealed.
    pub fn hint_text(&self) -> Option<String> {
        (self.hints > 0).then(|| {
            let shown: String = self
                .card
                .headword
                .chars()
                .take(self.hints as usize)
                .collect();
            format!("hint: {shown}")
        })
    }
}

pub enum Screen {
    /// Study before covering: the word in full.
    Look(Shown),
    /// Typing the word: Recall, or Study once covered.
    Answer(Shown),
    /// After a miss. `covered` hides the proof marks (a word missed twice: look, then
    /// cover and write); `looking` is the moment before covering, with no box yet.
    Retype {
        shown: Shown,
        outcome: Outcome,
        covered: bool,
        looking: bool,
    },
    /// After a right answer or a retype.
    Result {
        shown: Shown,
        outcome: Outcome,
        retyped: bool,
        /// `dd` was pressed.
        suspended: bool,
    },
    Summary {
        summary: Summary,
        due_tomorrow: u32,
    },
    /// Nothing at all to practise.
    Empty,
}

/// A screen's lines, already wrapped to the column, and the row where the answer
/// box goes (the app draws the box, since it owns the editor).
pub struct View {
    pub lines: Vec<Line<'static>>,
    pub box_row: Option<usize>,
}

impl Screen {
    /// The screen's lines for a column `width` wide and `height` tall. Screens without
    /// a box keep their last line (what to press) however short the column is.
    pub fn view(&self, theme: &Theme, width: usize, height: usize) -> View {
        let mut v = Lines::new(theme, width);
        match self {
            Screen::Look(shown) => look(&mut v, shown),
            Screen::Answer(shown) => answer(&mut v, shown),
            Screen::Retype {
                shown,
                outcome,
                covered,
                looking,
            } => retype(&mut v, &shown.card, outcome, *covered, *looking),
            Screen::Result {
                shown,
                outcome,
                retyped,
                suspended,
            } => result(&mut v, shown, outcome, *retyped, *suspended),
            Screen::Summary {
                summary,
                due_tomorrow,
            } => summary_screen(&mut v, summary, *due_tomorrow, height),
            Screen::Empty => {
                v.text("Nothing to practise right now.", theme.heading);
                v.blank();
                v.text(
                    "Every word is suspended, or this session has shown them all.",
                    theme.text,
                );
                v.blank();
                v.text(":q to quit", theme.dim);
            }
        }
        let mut lines = v.lines;
        if v.box_row.is_none() && lines.len() > height && height > 0 {
            let footer = lines.pop().expect("more lines than the height");
            lines.truncate(height - 1);
            lines.push(footer);
        }
        View {
            lines,
            box_row: v.box_row,
        }
    }
}

/// Study, before covering.
fn look(v: &mut Lines, shown: &Shown) {
    let card = &shown.card;
    let why = match shown.show.showing {
        Showing::AfterMiss => "study · once more, after the miss",
        _ if card.memory.is_some() => "study · missed twice, so look again",
        _ => "study · a new word",
    };
    v.text(why, v.theme.dim);
    v.blank();
    v.text(card.syllabled(), v.theme.heading);
    v.text(&pos_definition(card), v.theme.text);
    v.blank();
    tip_and_mnemonic(v, card);
    if let Some(sentence) = shown.sentence() {
        v.blank();
        v.text(sentence, v.theme.text);
    }
    v.blank();
    v.text("Enter: cover it and type it from memory", v.theme.dim);
}

/// The front with a box: Recall, Listen, or Study covered.
fn answer(v: &mut Lines, shown: &Shown) {
    let card = &shown.card;
    // Listen: only the gapped sentence; the word and the sentence are said aloud.
    if shown.mode == Mode::Listen {
        v.text(
            "listen · type the word you hear (<leader>l, <leader>s say it again)",
            v.theme.dim,
        );
        v.blank();
        if let Some(sentence) = shown
            .sentence()
            .and_then(|s| cloze::cloze(s, &card.headword))
        {
            v.text(&sentence, v.theme.text);
        }
        v.blank();
        if let Some(hint) = shown.hint_text() {
            v.text(&hint, v.theme.dim);
        }
        v.answer_box();
        return;
    }
    if shown.mode == Mode::Study {
        v.text("study · now type it from memory", v.theme.dim);
        v.blank();
    }
    let letters = cloze::letters(&card.headword);
    let pos = card
        .pos
        .as_deref()
        .map_or(String::new(), |p| format!("{p} · "));
    v.text(&format!("{pos}{letters} letters"), v.theme.text);
    if let Some(definition) = &card.definition {
        v.text(
            &cloze::mask(definition, &card.headword, &cloze::gap(&card.headword)),
            v.theme.text,
        );
    }
    if shown.mode == Mode::Recall
        && let Some(sentence) = shown
            .sentence()
            .and_then(|s| cloze::cloze(s, &card.headword))
    {
        v.blank();
        v.text(&sentence, v.theme.text);
    }
    v.blank();
    if let Some(hint) = shown.hint_text() {
        v.text(&hint, v.theme.dim);
    }
    v.answer_box();
}

fn retype(v: &mut Lines, card: &Card, outcome: &Outcome, covered: bool, looking: bool) {
    let word = card.headword.as_str();
    v.mark("✗", "not quite", v.theme.error);
    v.blank();
    if !covered || looking {
        proof_marks(v, &outcome.ops);
        // Missed again: my mnemonic, while the word is in view (a split such as
        // Wed-nes-day would spell a covered word out).
        if let Some(mnemonic) = &card.mnemonic {
            v.text(&format!("mnemonic: {mnemonic}"), v.theme.text);
        }
        v.blank();
    }
    labels(v, &outcome.labels, &outcome.typed, word);
    v.blank();
    if looking {
        v.text(
            "You've missed this one twice. Look at it, then cover it.",
            v.theme.text,
        );
        v.text("Enter: cover it and type it from memory", v.theme.dim);
    } else if covered {
        v.text("Type it from memory to go on:", v.theme.dim);
        v.answer_box();
    } else {
        v.text("Type it correctly to go on:", v.theme.dim);
        v.answer_box();
    }
}

fn result(v: &mut Lines, shown: &Shown, outcome: &Outcome, retyped: bool, suspended: bool) {
    let card = &shown.card;
    if outcome.gave_up {
        v.mark("✓", &card.headword, v.theme.good);
        v.text(
            "but the hints gave half of it away, so it counts as a miss",
            v.theme.dim,
        );
    } else if retyped {
        v.mark("✓", &format!("{} (retyped)", card.headword), v.theme.good);
    } else {
        v.mark("✓", &card.headword, v.theme.good);
        if let Verdict::Correct { note: Some(note) } = &outcome.verdict {
            v.text(note, v.theme.dim);
        }
    }
    v.blank();
    v.text(card.syllabled(), v.theme.heading);
    tip_and_mnemonic(v, card);
    v.blank();
    v.text(&rating_line(shown, outcome), v.theme.dim);
    if suspended {
        v.text("suspended: it won't come back · u to undo", v.theme.text);
    }
    v.blank();
    v.text(
        "Enter: next · 1-4 change the rating · gm mnemonic",
        v.theme.dim,
    );
}

/// What the answer did to the schedule.
fn rating_line(shown: &Shown, outcome: &Outcome) -> String {
    let later = match (shown.show.showing, shown.mode, outcome.correct) {
        (Showing::First, Mode::Study, _) => " · it comes back later in this session",
        (Showing::First | Showing::AfterStudy, m, false) if m.recalls() => {
            " · it comes back later in this session"
        }
        _ => "",
    };
    let rated = match (outcome.review, outcome.unrated) {
        (Some(review), _) => {
            let when = match review.interval_days {
                1 => "back tomorrow".to_string(),
                n => format!("next in {n} days"),
            };
            format!("{} · {when}", review.rating.name())
        }
        (None, Some(Unrated::Study)) => "study answers aren't rated".into(),
        (None, Some(Unrated::AlreadyToday)) => {
            "not rated: only the first answer each day counts".into()
        }
        (None, Some(Unrated::NotDue)) => "not rated: it isn't due yet".into(),
        (None, None) => String::new(),
    };
    format!("{rated}{later}")
}

fn summary_screen(v: &mut Lines, summary: &Summary, due_tomorrow: u32, height: usize) {
    v.text("Session done", v.theme.heading);
    v.blank();
    v.text(
        &format!(
            "right first time   {}/{}",
            summary.right_first_time, summary.recalled
        ),
        v.theme.text,
    );
    v.text(&format!("due tomorrow       {due_tomorrow}"), v.theme.text);
    if !summary.to_watch.is_empty() {
        v.blank();
        v.text("words to watch", v.theme.text);
        // The other eight lines always show; the list gets what's left.
        let room = height.saturating_sub(8).max(1);
        let shown = if summary.to_watch.len() > room {
            room - 1
        } else {
            room
        };
        for (word, typed) in summary.to_watch.iter().take(shown) {
            let how = match typed {
                Some(typed) => format!("I wrote {typed}"),
                None => "the hints gave it away".to_string(),
            };
            v.text(&format!("  {word:<18} {how}"), v.theme.text);
        }
        if summary.to_watch.len() > shown {
            let more = summary.to_watch.len() - shown;
            v.text(&format!("  … and {more} more"), v.theme.dim);
        }
    }
    v.blank();
    v.text("Enter: keep going · :q to stop", v.theme.dim);
}

fn pos_definition(card: &Card) -> String {
    match (&card.pos, &card.definition) {
        (Some(pos), Some(def)) => format!("{pos} · {def}"),
        (Some(pos), None) => pos.clone(),
        (None, Some(def)) => def.clone(),
        (None, None) => String::new(),
    }
}

fn tip_and_mnemonic(v: &mut Lines, card: &Card) {
    if let Some(tip) = &card.tip {
        v.text(tip, v.theme.text);
    }
    if let Some(mnemonic) = &card.mnemonic {
        v.text(&format!("mnemonic: {mnemonic}"), v.theme.text);
    }
}

/// My attempt above the right spelling, with the marks between. Wrong and extra
/// letters are struck through; the mark row says the same thing without styling.
pub(super) fn proof_marks(v: &mut Lines, ops: &[spell_core::align::Op]) {
    let columns = proof::columns(ops);
    let [typed, marks, target] = proof::rows(&columns);
    let typed_spans: Vec<Span<'static>> = columns
        .iter()
        .zip(typed.chars())
        .map(|(col, c)| {
            let style = match col.mark {
                Mark::Wrong | Mark::Extra => v.theme.bad,
                _ => v.theme.text,
            };
            Span::styled(c.to_string(), style)
        })
        .collect();
    let indent = || Span::raw("  ");
    v.lines
        .push(Line::from([vec![indent()], typed_spans].concat()));
    v.lines.push(Line::from(vec![
        indent(),
        Span::styled(marks, v.theme.error),
    ]));
    v.lines.push(Line::from(vec![
        indent(),
        Span::styled(target, v.theme.heading),
    ]));
}

/// Each label with its fix tip. A homophone slip between a pair like kerb/curb gets
/// the tip that tells them apart by meaning.
fn labels(v: &mut Lines, labels: &[Label], typed: &str, word: &str) {
    for label in labels {
        let info = label.info();
        let tip = match label {
            Label::Homophone => homophones::meaning_tip(typed, word).unwrap_or(info.tip),
            _ => info.tip,
        };
        v.text(&format!("{}: {tip}", info.name), v.theme.text);
    }
}

/// Builds a screen's lines, wrapping text to the column width.
pub(super) struct Lines<'t> {
    pub theme: &'t Theme,
    pub width: usize,
    pub lines: Vec<Line<'static>>,
    pub box_row: Option<usize>,
}

impl<'t> Lines<'t> {
    pub fn new(theme: &'t Theme, width: usize) -> Lines<'t> {
        Lines {
            theme,
            width: width.max(1),
            lines: Vec::new(),
            box_row: None,
        }
    }

    pub fn blank(&mut self) {
        self.lines.push(Line::default());
    }

    pub fn text(&mut self, text: &str, style: Style) {
        for line in wrap(text, self.width) {
            self.lines.push(Line::from(Span::styled(line, style)));
        }
    }

    /// `✓ outline`: the sign in its colour, the rest plain.
    pub fn mark(&mut self, sign: &str, text: &str, style: Style) {
        self.lines.push(Line::from(vec![
            Span::styled(sign.to_string(), style),
            Span::raw(" "),
            Span::styled(text.to_string(), self.theme.heading),
        ]));
    }

    pub fn answer_box(&mut self) {
        self.box_row = Some(self.lines.len());
        self.blank();
    }
}

/// Word-wraps `text` to `width` columns. A word longer than the line is cut. A line
/// that fits is kept exactly, spaces and all, so columns in the summary line up.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    if text.chars().count() <= width {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let fits = line.chars().count() + 1 + word.chars().count() <= width;
        if !line.is_empty() && !fits {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        while line.chars().count() > width {
            let rest: String = line.chars().skip(width).collect();
            lines.push(line.chars().take(width).collect());
            line = rest;
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// The rating a 1–4 key stands for.
pub fn rating_of(n: u8) -> Rating {
    Rating::from_number(n).expect("1 to 4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_between_words() {
        assert_eq!(
            wrap("a general plan that gives", 10),
            vec!["a general", "plan that", "gives"]
        );
        assert_eq!(wrap("", 10), vec![""]);
        assert_eq!(wrap("abcdefghijkl", 5), vec!["abcde", "fghij", "kl"]);
    }
}
