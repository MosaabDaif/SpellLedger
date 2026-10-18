//! spell-core: everything Spell Ledger knows that isn't about the terminal.
//!
//! - Storage: [`db`] (the ledger and its migrations), [`day`] (what "today" means),
//!   [`options`], [`paths`].
//! - What a miss was: [`align`] (the alignment), [`proof`] (the proof marks),
//!   [`labels`] (the classifier), with [`homophones`] and [`variants`]; [`grade`] says
//!   right or wrong.
//! - Practice: [`packs`] and [`seed`] (the built-in words), [`scheduler`] (FSRS),
//!   [`practice`] (the queue, the session and saving answers), [`cloze`], [`status`].
//!
//! Text checking arrives in later milestones (see SPEC.md).

pub mod align;
pub mod backup;
pub mod capture;
pub mod check;
pub mod cloze;
pub mod csv;
pub mod day;
pub mod db;
pub mod dictation;
pub mod grade;
pub mod homophones;
pub mod hyphen;
pub mod labels;
pub mod learning;
pub mod lex;
pub mod options;
pub mod packs;
pub mod paths;
pub mod phonetic;
pub mod plan;
pub mod practice;
pub mod progress;
pub mod proof;
pub mod scheduler;
pub mod seed;
pub mod status;
pub mod suggest;
pub mod test;
pub mod tts;
pub mod variants;
pub mod words;
pub mod writing;

#[cfg(test)]
mod test_dir;
