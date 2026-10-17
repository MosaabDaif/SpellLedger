//! Copies of the ledger. `VACUUM INTO` writes a consistent single-file copy even while
//! another `spell` has the ledger open; restoring one is copying it back over
//! `ledger.db`. `lex.db` is never backed up: it can be rebuilt.
//!
//! - The app makes one each day, the first time it opens that day, in
//!   `$XDG_DATA_HOME/spell-ledger/backups/ledger-YYYY-MM-DD.db`, and keeps the last
//!   [`KEEP`].
//! - `spell backup <path>` makes one by hand.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use rusqlite::Connection;

use crate::day;

/// How many daily backups are kept.
pub const KEEP: usize = 7;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0} already exists: choose another path")]
    Exists(PathBuf),
    #[error("{0}: the path isn't valid UTF-8")]
    NotUtf8(PathBuf),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not copy the ledger: {0}")]
    Sql(#[from] rusqlite::Error),
}

/// `spell backup <path>`: a copy of the ledger at `path`, which mustn't exist.
pub fn copy_to(conn: &Connection, path: &Path) -> Result<(), BackupError> {
    if path.exists() {
        return Err(BackupError::Exists(path.to_path_buf()));
    }
    vacuum_into(conn, path)
}

/// Today's backup in `dir`, unless it's already there. Returns the new file, if one
/// was made. The oldest are removed so only the last [`KEEP`] stay.
pub fn daily(conn: &Connection, dir: &Path, today: Date) -> Result<Option<PathBuf>, BackupError> {
    let io = |source| BackupError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let path = dir.join(format!("ledger-{}.db", day::key(today)));
    if path.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(io)?;
    // Written under another name first, so a copy cut short never looks like a backup.
    let partial = dir.join(format!(".ledger-{}.db.partial", day::key(today)));
    if partial.exists() {
        std::fs::remove_file(&partial).map_err(io)?;
    }
    vacuum_into(conn, &partial)?;
    std::fs::rename(&partial, &path).map_err(io)?;
    prune(dir).map_err(io)?;
    Ok(Some(path))
}

fn vacuum_into(conn: &Connection, path: &Path) -> Result<(), BackupError> {
    let target = path
        .to_str()
        .ok_or_else(|| BackupError::NotUtf8(path.to_path_buf()))?;
    conn.execute("VACUUM INTO ?1", [target])?;
    Ok(())
}

/// Removes daily backups beyond the newest [`KEEP`]. Other files are left alone.
fn prune(dir: &Path) -> std::io::Result<()> {
    let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_daily))
        .collect();
    // The date in the name sorts as text.
    backups.sort();
    let extra = backups.len().saturating_sub(KEEP);
    for old in &backups[..extra] {
        std::fs::remove_file(old)?;
    }
    Ok(())
}

/// `ledger-2026-10-18.db`.
fn is_daily(name: &str) -> bool {
    name.strip_prefix("ledger-")
        .and_then(|rest| rest.strip_suffix(".db"))
        .is_some_and(|date| date.parse::<Date>().is_ok() && date.len() == 10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Ledger;
    use crate::test_dir::TempDir;
    use jiff::civil::date;

    fn ledger(dir: &TempDir) -> Ledger {
        let ledger = Ledger::open(&dir.path().join("ledger.db")).unwrap();
        ledger.set_meta("mine", "yes").unwrap();
        ledger
    }

    #[test]
    fn a_copy_holds_the_ledger_and_refuses_to_overwrite() {
        let dir = TempDir::new("backup-copy");
        let ledger = ledger(&dir);
        let out = dir.path().join("copy.db");
        copy_to(ledger.conn(), &out).unwrap();
        let copy = Ledger::open(&out).unwrap();
        assert_eq!(copy.meta("mine").unwrap().as_deref(), Some("yes"));
        assert!(matches!(
            copy_to(ledger.conn(), &out),
            Err(BackupError::Exists(_))
        ));
    }

    #[test]
    fn one_backup_a_day_and_only_the_last_seven_stay() {
        let dir = TempDir::new("backup-daily");
        let ledger = ledger(&dir);
        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("notes.txt"), "mine").unwrap();
        for d in 1..=9 {
            let made = daily(ledger.conn(), &backups, date(2026, 10, d)).unwrap();
            assert!(made.is_some());
        }
        assert_eq!(
            daily(ledger.conn(), &backups, date(2026, 10, 9)).unwrap(),
            None,
            "once a day"
        );
        let mut names: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "ledger-2026-10-03.db",
                "ledger-2026-10-04.db",
                "ledger-2026-10-05.db",
                "ledger-2026-10-06.db",
                "ledger-2026-10-07.db",
                "ledger-2026-10-08.db",
                "ledger-2026-10-09.db",
                "notes.txt",
            ]
        );
        let copy = Ledger::open(&backups.join("ledger-2026-10-09.db")).unwrap();
        assert_eq!(copy.meta("mine").unwrap().as_deref(), Some("yes"));
    }
}
