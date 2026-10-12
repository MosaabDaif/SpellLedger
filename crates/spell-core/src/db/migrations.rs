//! Schema migrations, tracked with SQLite's `PRAGMA user_version`.
//!
//! `MIGRATIONS[i]` upgrades the schema from version `i` to `i + 1`. Once a migration
//! has run on a real ledger it must never change: fix mistakes by appending a new one.

use rusqlite::Connection;

use super::DbError;

const MIGRATIONS: &[&str] = &[include_str!("migrations/001_initial.sql")];

/// The schema version this build of the app writes.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// Reads the schema version stored in the file. A brand new file reads as 0.
pub fn schema_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Brings the file up to `SCHEMA_VERSION` and returns the version it started at.
///
/// Each migration runs in its own transaction together with its `user_version` bump,
/// so a crash halfway leaves the file at the last complete version.
pub fn migrate(conn: &mut Connection) -> Result<u32, DbError> {
    let start = schema_version(conn)?;
    if start > SCHEMA_VERSION {
        // Opened by a newer build. Writing to it could corrupt data that build relies on.
        return Err(DbError::TooNew {
            found: start,
            supported: SCHEMA_VERSION,
        });
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(start as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index as u32 + 1)?;
        tx.commit()?;
    }
    Ok(start)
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
            "lex_defs",
            "lex_variants",
            "lex_wordlist",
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
