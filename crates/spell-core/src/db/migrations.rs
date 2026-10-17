//! Schema migrations, tracked with SQLite's `PRAGMA user_version`.
//!
//! `MIGRATIONS[i]` upgrades the schema from version `i` to `i + 1`. Once a migration
//! has run on a real ledger it must never change: fix mistakes by appending a new one.

use rusqlite::Connection;

use super::DbError;

const MIGRATIONS: &[&str] = &[
    include_str!("migrations/001_initial.sql"),
    include_str!("migrations/002_hints.sql"),
    include_str!("migrations/003_last_wrong.sql"),
    include_str!("migrations/004_hidden_sentences.sql"),
    include_str!("migrations/005_writing_hash.sql"),
    include_str!("migrations/006_writing_end_hash.sql"),
    include_str!("migrations/007_my_sentences.sql"),
    include_str!("migrations/008_fixed_day.sql"),
];

/// The schema version this build of the app writes.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// Reads the schema version stored in the file. A brand new file reads as 0.
pub fn schema_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Brings the file up to `SCHEMA_VERSION` and returns the version it started at.
pub fn migrate(conn: &mut Connection) -> Result<u32, DbError> {
    apply(conn, MIGRATIONS)
}

/// Runs the migrations in `migrations` that the file hasn't had yet.
///
/// Each migration runs in its own transaction together with its `user_version` bump,
/// so a crash halfway leaves the file at the last complete version.
///
/// Foreign keys are off while migrations run. SQLite changes a CHECK or a column only
/// by rebuilding the table (create a new one, copy, drop the old one), and with foreign
/// keys on, that DROP would cascade into cards and reviews and wipe them. The pragma
/// can't change inside a transaction, so it goes off around them, and each migration
/// checks the keys itself before committing (SQLite's documented recipe).
fn apply(conn: &mut Connection, migrations: &[&str]) -> Result<u32, DbError> {
    let start = schema_version(conn)?;
    let latest = migrations.len() as u32;
    if start > latest {
        // Opened by a newer build. Writing to it could corrupt data that build relies on.
        return Err(DbError::TooNew {
            found: start,
            supported: latest,
        });
    }
    if start == latest {
        return Ok(start);
    }
    conn.pragma_update(None, "foreign_keys", false)?;
    let result = run_pending(conn, migrations, start);
    conn.pragma_update(None, "foreign_keys", true)?;
    result.map(|()| start)
}

fn run_pending(conn: &mut Connection, migrations: &[&str], start: u32) -> Result<(), DbError> {
    for (index, sql) in migrations.iter().enumerate().skip(start as usize) {
        let version = index as u32 + 1;
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        let broken: u32 =
            tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if broken > 0 {
            // Dropping `tx` rolls the migration back.
            return Err(DbError::BrokenKeys {
                version,
                rows: broken,
            });
        }
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_database_reaches_the_latest_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), 0);
        assert_eq!(schema_version(&conn).unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn migrating_twice_is_a_no_op() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(schema_version(&conn).unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn refuses_a_file_from_a_newer_build() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        let err = migrate(&mut conn).unwrap_err();
        assert!(matches!(err, DbError::TooNew { .. }), "{err}");
    }

    /// A ledger at the latest version with one word, its card and a review.
    fn ledger_with_a_card() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO words (id, headword, origin, created_at) VALUES (1, 'rhythm', 'builtin', 0);
             INSERT INTO cards (word_id) VALUES (1);
             INSERT INTO reviews (word_id, at, day, rating, mode, elapsed_days, stability, difficulty, due_day)
             VALUES (1, 0, '2026-10-12', 3, 'recall', 0, 2.3, 5.0, '2026-10-14');",
        )
        .unwrap();
        conn
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    #[test]
    fn rebuilding_a_table_keeps_the_rows_that_point_at_it() {
        let mut conn = ledger_with_a_card();
        // How SQLite changes a CHECK: build a new table, copy, drop the old one, rename.
        let rebuild = "CREATE TABLE words_new (id INTEGER PRIMARY KEY, headword TEXT NOT NULL,
                                               origin TEXT NOT NULL, created_at INTEGER NOT NULL);
                       INSERT INTO words_new SELECT id, headword, origin, created_at FROM words;
                       DROP VIEW error_log;
                       DROP TABLE words;
                       ALTER TABLE words_new RENAME TO words;";
        let mut migrations = MIGRATIONS.to_vec();
        migrations.push(rebuild);
        apply(&mut conn, &migrations).unwrap();
        assert_eq!(count(&conn, "cards"), 1, "the DROP must not cascade");
        assert_eq!(count(&conn, "reviews"), 1);
        let on: bool = conn
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert!(on, "foreign keys are back on afterwards");
    }

    #[test]
    fn a_migration_that_breaks_foreign_keys_is_rolled_back() {
        let mut conn = ledger_with_a_card();
        let mut migrations = MIGRATIONS.to_vec();
        migrations.push("DELETE FROM words;");
        let err = apply(&mut conn, &migrations).unwrap_err();
        assert!(matches!(err, DbError::BrokenKeys { rows: 2, .. }), "{err}");
        assert_eq!(schema_version(&conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(count(&conn, "words"), 1);
    }

    #[test]
    fn every_spec_table_exists() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        for name in [
            "words",
            "cards",
            "reviews",
            "attempts",
            "sessions",
            "writings",
            "daily",
            "plans",
            "plan_days",
            "test_words",
            "user_dict",
            "meta",
            "error_log",
        ] {
            let found: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE name = ?1",
                    [name],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "missing table or view: {name}");
        }
    }
}
