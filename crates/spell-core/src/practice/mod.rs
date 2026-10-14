//! Practice: the daily session.
//!
//! - [`queue`] picks a batch of words: due error-log words, other due words, new ones.
//! - [`session`] runs a batch in memory: the order, the re-shows, the summary.
//! - [`card`] loads a word as practice shows it and works out its mode.
//! - [`record`] saves every answer, and the FSRS review when it's graded.
//!
//! The terminal side (`spell::tui::practice`) only shows these and passes keys on.

pub mod card;
pub mod queue;
pub mod record;
pub mod sentences;
pub mod session;

pub use card::{Card, Mode};
pub use queue::{Batch, Fill, Limits, Selection};
pub use record::{Answer, Judge, Outcome, Review, Unrated};
pub use session::{Session, Show, Showing, Summary};
