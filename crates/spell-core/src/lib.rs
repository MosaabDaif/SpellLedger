//! spell-core: everything Spell Ledger knows that isn't about the terminal.
//!
//! M0 holds the storage layer, options and what "today" means. Scheduling,
//! alignment, the classifier and text checking arrive in later milestones (see SPEC.md).

pub mod day;
pub mod db;
pub mod options;
pub mod paths;
pub mod status;
