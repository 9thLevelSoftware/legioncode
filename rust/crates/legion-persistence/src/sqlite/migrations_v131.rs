use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS product_decision_provenance_archives(project_id TEXT PRIMARY KEY,manifest_json TEXT NOT NULL);
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(131,'PortableDecisionProvenance');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn decision_provenance_archive_migration_is_idempotent() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);")?;
        super::apply(&conn)?;
        conn.execute(
            "INSERT INTO product_decision_provenance_archives VALUES('source','archive bytes')",
            [],
        )?;
        super::apply(&conn)?;
        let rows: (u64, String) = conn.query_row(
            "SELECT count(*),manifest_json FROM product_decision_provenance_archives",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(rows, (1, "archive bytes".into()));
        Ok(())
    }
}
