use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_check_source_captures') WHERE name='stdout_digest')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        tx.execute_batch(
            "ALTER TABLE workflow_board_check_source_captures ADD COLUMN stdout_digest TEXT;",
        )?;
    }
    tx.execute_batch(
        "INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(133,'WorkflowCheckStdoutIdentity');",
    )?;
    tx.commit()
}
