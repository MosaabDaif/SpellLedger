//! spell-core: everything Spell Ledger knows that isn't about the terminal.
//!
//! M0 holds the storage layer and options. Scheduling, alignment, the classifier
//! and text checking arrive in later milestones (see SPEC.md).

pub mod db;
pub mod options;
pub mod paths;
pub mod status;
