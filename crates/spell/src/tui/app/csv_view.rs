//! `:export csv <path>` and `:import csv <path>`: my words as CSV (see
//! `spell_core::csv`).

use std::path::PathBuf;

use jiff::Timestamp;
use spell_core::csv;

use super::App;
use super::writing_view::expand_home;

impl App {
    /// `:export csv <path>`. An existing file is never overwritten.
    pub(super) fn export_command(&mut self, args: &str) {
        let Some(path) = csv_path(args) else {
            return self.error("usage: :export csv <path>".into());
        };
        if path.exists() {
            return self.error(format!("E13: File exists: {}", path.display()));
        }
        let (text, n) = match csv::export(self.ledger.conn()) {
            Ok(export) => export,
            Err(e) => return self.error(format!("could not read the ledger: {e}")),
        };
        match std::fs::write(&path, text) {
            Ok(()) => {
                let s = if n == 1 { "" } else { "s" };
                self.info(&format!("exported {n} word{s} to {}", path.display()));
            }
            Err(e) => self.error(format!("can't write {}: {e}", path.display())),
        }
    }

    /// `:import csv <path>`.
    pub(super) fn import_command(&mut self, args: &str) {
        let Some(path) = csv_path(args) else {
            return self.error("usage: :import csv <path>".into());
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => return self.error(format!("can't read {}: {e}", path.display())),
        };
        let imported = match csv::import(
            self.ledger.conn_mut(),
            self.lexicon.as_ref(),
            self.options.spelling,
            &text,
            Timestamp::now(),
        ) {
            Ok(imported) => imported,
            Err(e) => return self.error(e.to_string()),
        };
        self.refresh_counts();
        let mut line = format!(
            "imported {} new · {} already yours",
            imported.added, imported.updated
        );
        if let Some(first) = imported.skipped.first() {
            line.push_str(&format!(" · {} skipped ({first}", imported.skipped.len()));
            if imported.skipped.len() > 1 {
                line.push_str(", …");
            }
            line.push(')');
        }
        self.info(&line);
    }
}

/// The path after `csv`, the only format there is.
fn csv_path(args: &str) -> Option<PathBuf> {
    let path = args.trim().strip_prefix("csv")?.trim();
    (!path.is_empty()).then(|| expand_home(path))
}
