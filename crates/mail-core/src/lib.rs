//! Core mail logic (headless, UI-free).

pub mod body;
pub mod error;
pub mod imap;
pub mod mime;
pub mod model;
pub mod sanitize;
pub mod store;
pub mod sync;
pub mod thread;

/// Verifies at runtime that the bundled SQLite engine has FTS5 enabled.
pub fn verify_sqlite_fts5() -> rusqlite::Result<()> {
    let conn = rusqlite::Connection::open_in_memory()?;
    conn.execute_batch(
        "
        CREATE VIRTUAL TABLE fts_probe USING fts5(subject, body);
        INSERT INTO fts_probe(subject, body) VALUES ('Hello Slate', 'Testing bundled FTS5 search');
        ",
    )?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM fts_probe WHERE fts_probe MATCH 'Slate'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::verify_sqlite_fts5;

    #[test]
    fn sqlite_bundled_fts5_works() {
        verify_sqlite_fts5().expect("bundled SQLite must support FTS5");
    }
}
