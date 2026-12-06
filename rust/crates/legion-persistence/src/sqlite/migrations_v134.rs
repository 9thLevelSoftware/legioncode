use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS product_acceptance_history_archives(project_id TEXT PRIMARY KEY,manifest_json TEXT NOT NULL); INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(134,'PortableAcceptanceHistory');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn acceptance_archive_migration_preserves_rows_on_reapply() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL)")?;
        super::apply(&conn)?;
        conn.execute(
            "INSERT INTO product_acceptance_history_archives VALUES('project','historical proof')",
            [],
        )?;
        super::apply(&conn)?;
        let proof:String=conn.query_row("SELECT manifest_json FROM product_acceptance_history_archives WHERE project_id='project'",[],|r|r.get(0))?;
        assert_eq!(proof, "historical proof");
        Ok(())
    }
}
