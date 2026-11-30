use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_check_source_captures') WHERE name='runner_digest')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        tx.execute_batch(
            "ALTER TABLE workflow_board_check_source_captures ADD COLUMN runner_digest TEXT;",
        )?;
    }
    tx.execute_batch(
        "INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(130,'WorkflowCheckRunnerIdentity');",
    )?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn adds_runner_identity_without_rewriting_old_receipts() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE workflow_board_check_receipts(id TEXT PRIMARY KEY);
             INSERT INTO workflow_board_check_receipts VALUES('old');
             CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT);",
        )?;
        super::super::migrations_v117::apply(&conn)?;
        conn.execute_batch("INSERT INTO workflow_board_check_source_captures VALUES('old',1,'sha256:source','tracked-nonignored-or-bounded-source','now');")?;
        super::apply(&conn)?;
        super::apply(&conn)?;
        let record: (String, Option<String>) = conn.query_row(
            "SELECT source_digest, runner_digest FROM workflow_board_check_source_captures WHERE receipt_id='old'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(record, ("sha256:source".to_owned(), None));
        Ok(())
    }
}
