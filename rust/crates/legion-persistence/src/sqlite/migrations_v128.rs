use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_decisions') WHERE name='followup_json')", [], |row| row.get(0))?;
    if !present {
        tx.execute_batch("ALTER TABLE workflow_board_decisions ADD COLUMN followup_json TEXT;")?;
    }
    tx.execute_batch("INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(128,'WorkflowDecisionFollowups');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn upgrades_existing_decisions_idempotently() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE workflow_board_decisions(decision_id TEXT);INSERT INTO workflow_board_decisions VALUES('existing');CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT);")?;
        super::apply(&conn)?;
        super::apply(&conn)?;
        let row: (String, Option<String>) = conn.query_row(
            "SELECT decision_id,followup_json FROM workflow_board_decisions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(row, ("existing".to_owned(), None));
        Ok(())
    }
}
