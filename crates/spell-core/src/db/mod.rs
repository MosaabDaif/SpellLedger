//! The ledger: one SQLite file holding everything I've practised and written.

mod migrations;

use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

pub use migrations::{SCHEMA_VERSION, schema_version};

/// A SQLite result, for callers (the TUI) that don't depend on rusqlite themselves.
pub type SqlResult<T> = rusqlite::Result<T>;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("could not create {path}: {source}")]
    CreateDir {
        path: String,
        source: std::io::Error,
    },
    #[error(
        "the ledger uses schema version {found}, but this build only knows up to {supported}; \
         update spell before opening it"
    )]
    TooNew { found: u32, supported: u32 },
    #[error(
        "the ledger is at schema version {found}, not the one this build reads; run `spell` once to update it"
    )]
    OtherVersion { found: u32 },
    #[error(
        "migration {version} left {rows} rows pointing at rows that don't exist; nothing was changed"
    )]
    BrokenKeys { version: u32, rows: u32 },
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

/// An open, migrated ledger.
pub struct Ledger {
    conn: Connection,
}

impl Ledger {
    /// Opens (or creates) the ledger file, creating its directory if needed, and migrates it.
    pub fn open(path: &Path) -> Result<Ledger, DbError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| DbError::CreateDir {
                path: dir.display().to_string(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        // WAL lets `spell add` write from another shell while the TUI has the file open.
        // journal_mode is stored in the file, so this only does work the first time.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Ledger::setup(conn)
    }

    /// Opens the ledger only to read it, for `spell today` running beside practice.
    /// It never migrates, seeds or writes: a ledger at another schema version is an
    /// error saying to run `spell` once.
    ///
    /// SQLite opens a WAL file read-only even with no `-wal`/`-shm` beside it (it makes
    /// the shared-memory file itself). Should that ever fail, for example in a
    /// directory it can't write to, the file is opened read-write instead with
    /// `query_only` on, so SQLite still refuses every write.
    pub fn open_read_only(path: &Path) -> Result<Ledger, DbError> {
        use rusqlite::config::DbConfig;
        use rusqlite::{ErrorCode, OpenFlags};
        // Busy-wait before the first read, so a checkpoint in the practice process
        // is waited out rather than taken for a file that can't be opened.
        let open = |flags: OpenFlags| -> rusqlite::Result<Connection> {
            let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            schema_version(&conn)?;
            Ok(conn)
        };
        let conn = match open(OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(conn) => conn,
            // Only when read-only opening itself is the problem; any other error is real.
            Err(rusqlite::Error::SqliteFailure(e, _))
                if matches!(e.code, ErrorCode::CannotOpen | ErrorCode::ReadOnly) =>
            {
                let conn = open(OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                conn.pragma_update(None, "query_only", true)?;
                // query_only stops SQL writes; closing must not checkpoint the WAL into
                // the ledger either, if this is the last connection.
                conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
                conn
            }
            Err(e) => return Err(e.into()),
        };
        let found = schema_version(&conn)?;
        if found > SCHEMA_VERSION {
            return Err(DbError::TooNew {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        if found != SCHEMA_VERSION {
            return Err(DbError::OtherVersion { found });
        }
        Ok(Ledger { conn })
    }

    /// A throwaway ledger for tests.
    pub fn open_in_memory() -> Result<Ledger, DbError> {
        Ledger::setup(Connection::open_in_memory()?)
    }

    fn setup(mut conn: Connection) -> Result<Ledger, DbError> {
        // Both settings are per connection, so they're set on every open.
        conn.pragma_update(None, "foreign_keys", true)?;
        // Wait up to 5 s for a writer in another process instead of failing at once.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::migrate(&mut conn)?;
        Ok(Ledger { conn })
    }

    /// Reads a value from the `meta` table.
    ///
    /// One-off events (the first-run hint, seeding the packs) are recorded here rather
    /// than inferred from "this process created the file": `spell add` from a shell may
    /// be what creates it.
    pub fn meta(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// For transactions.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `spell today` starting with no other spell running: the ledger closed cleanly,
    /// so there's no -wal or -shm file beside it.
    #[test]
    fn read_only_opens_a_cleanly_closed_ledger_and_never_writes() {
        let dir = crate::test_dir::TempDir::new("read-only");
        let path = dir.path().join("ledger.db");
        drop(Ledger::open(&path).unwrap());
        let wal = dir.path().join("ledger.db-wal");
        assert!(!wal.exists(), "a clean close leaves no -wal file");

        let ledger = Ledger::open_read_only(&path).unwrap();
        let words: i64 = ledger
            .conn()
            .query_row("SELECT count(*) FROM words", [], |r| r.get(0))
            .unwrap();
        assert_eq!(words, 0);
        let write = ledger
            .conn()
            .execute("INSERT INTO meta (key, value) VALUES ('x', 'y')", []);
        assert!(write.is_err(), "writes are refused");
    }

    #[test]
    fn read_only_says_to_update_spell_for_a_newer_ledger() {
        let dir = crate::test_dir::TempDir::new("read-only-newer");
        let path = dir.path().join("ledger.db");
        drop(Ledger::open(&path).unwrap());
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        let err = Ledger::open_read_only(&path).err().unwrap();
        assert!(matches!(err, DbError::TooNew { .. }), "{err}");
    }

    #[test]
    fn read_only_refuses_another_schema_version() {
        let dir = crate::test_dir::TempDir::new("read-only-version");
        let path = dir.path().join("ledger.db");
        drop(Ledger::open(&path).unwrap());
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 1)
            .unwrap();
        let err = Ledger::open_read_only(&path).err().unwrap();
        assert!(err.to_string().contains("run `spell` once"), "{err}");
    }

    /// A unique path under the system temp dir; tests clean up after themselves.
    fn temp_db(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!("spell-core-test-{}-{name}", std::process::id()))
            .join("ledger.db")
    }

    #[test]
    fn open_creates_the_directory_and_uses_wal() {
        let path = temp_db("wal");
        let ledger = Ledger::open(&path).unwrap();
        ledger.set_meta("welcomed", "1").unwrap();
        let mode: String = ledger
            .conn()
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        drop(ledger);

        let again = Ledger::open(&path).unwrap();
        assert_eq!(
            again.meta("welcomed").unwrap().as_deref(),
            Some("1"),
            "meta survives a reopen"
        );
        assert_eq!(again.meta("missing").unwrap(), None);
        drop(again);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let ledger = Ledger::open_in_memory().unwrap();
        let err = ledger
            .conn()
            .execute("INSERT INTO cards (word_id) VALUES (999)", [])
            .unwrap_err();
        assert!(err.to_string().contains("FOREIGN KEY"), "{err}");
    }

    // The error log view and the "fixed" rule.

    fn add_word(ledger: &Ledger, headword: &str, stability: Option<f64>) -> i64 {
        let conn = ledger.conn();
        conn.execute(
            "INSERT INTO words (headword, origin, created_at) VALUES (?1, 'builtin', 0)",
            [headword],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO cards (word_id, stability) VALUES (?1, ?2)",
            rusqlite::params![id, stability],
        )
        .unwrap();
        id
    }

    fn attempt(ledger: &Ledger, word_id: i64, typed: &str, correct: bool, graded: bool, at: i64) {
        ledger
            .conn()
            .execute(
                "INSERT INTO attempts (word_id, target, typed, correct, graded, context, at, day)
                 VALUES (?1, (SELECT headword FROM words WHERE id = ?1), ?2, ?3, ?4, 'practice', ?5,
                         '2026-10-12')",
                rusqlite::params![word_id, typed, correct, graded, at],
            )
            .unwrap();
        // As practice does after every graded attempt.
        crate::practice::record::refresh_fixed(
            ledger.conn(),
            word_id,
            jiff::civil::date(2026, 10, 12),
        )
        .unwrap();
    }

    /// (misses, last_wrong, fixed) for a word, or None if it's not in the log.
    fn log_row(ledger: &Ledger, word_id: i64) -> Option<(i64, String, bool)> {
        ledger
            .conn()
            .query_row(
                "SELECT misses, last_wrong, fixed FROM error_log WHERE word_id = ?1",
                [word_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .ok()
    }

    #[test]
    fn words_never_missed_are_not_in_the_log() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = add_word(&ledger, "castle", Some(40.0));
        attempt(&ledger, id, "castle", true, true, 1);
        assert_eq!(log_row(&ledger, id), None);
    }

    #[test]
    fn a_miss_puts_the_word_in_the_log_with_the_last_wrong_spelling() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = add_word(&ledger, "separate", Some(1.0));
        attempt(&ledger, id, "seperate", false, true, 1);
        attempt(&ledger, id, "separete", false, true, 2);
        assert_eq!(log_row(&ledger, id), Some((2, "separete".into(), false)));
    }

    #[test]
    fn fixed_needs_three_right_in_a_row_and_thirty_days_stability() {
        let ledger = Ledger::open_in_memory().unwrap();
        let fixed = add_word(&ledger, "definitely", Some(30.0));
        let weak = add_word(&ledger, "necessary", Some(29.9));
        let short = add_word(&ledger, "rhythm", Some(45.0));
        for id in [fixed, weak, short] {
            attempt(&ledger, id, "x", false, true, 1);
            attempt(&ledger, id, "ok", true, true, 2);
            attempt(&ledger, id, "ok", true, true, 3);
        }
        attempt(&ledger, fixed, "ok", true, true, 4);
        attempt(&ledger, weak, "ok", true, true, 4);
        assert!(log_row(&ledger, fixed).unwrap().2, "3 right, stability 30");
        assert!(!log_row(&ledger, weak).unwrap().2, "stability below 30");
        assert!(
            !log_row(&ledger, short).unwrap().2,
            "only 2 right since the miss"
        );
    }

    #[test]
    fn a_new_miss_unfixes_a_word() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = add_word(&ledger, "rhythm", Some(60.0));
        attempt(&ledger, id, "rythm", false, true, 1);
        for at in 2..=4 {
            attempt(&ledger, id, "rhythm", true, true, at);
        }
        assert!(log_row(&ledger, id).unwrap().2);
        attempt(&ledger, id, "rythym", false, true, 5);
        assert_eq!(log_row(&ledger, id), Some((2, "rythym".into(), false)));
    }

    #[test]
    fn deleted_words_leave_the_log_but_keep_their_history() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = add_word(&ledger, "seperete", Some(1.0));
        attempt(&ledger, id, "seprete", false, true, 1);
        assert!(log_row(&ledger, id).is_some());
        ledger
            .conn()
            .execute("UPDATE words SET deleted_at = 2 WHERE id = ?1", [id])
            .unwrap();
        assert_eq!(log_row(&ledger, id), None);
        let kept: i64 = ledger
            .conn()
            .query_row(
                "SELECT count(*) FROM attempts WHERE word_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
    }

    #[test]
    fn repeats_within_a_session_are_ignored() {
        let ledger = Ledger::open_in_memory().unwrap();
        let id = add_word(&ledger, "weird", Some(40.0));
        attempt(&ledger, id, "wierd", false, true, 1);
        // Same-session repeats: neither the miss nor the passes count.
        attempt(&ledger, id, "wierd", false, false, 2);
        for at in 3..=5 {
            attempt(&ledger, id, "weird", true, false, at);
        }
        assert_eq!(log_row(&ledger, id), Some((1, "wierd".into(), false)));
    }
}
