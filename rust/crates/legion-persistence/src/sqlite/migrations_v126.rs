use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS workflow_board_committed_projections
         ON workflow_board_write_journal(card_id, target_path, revision)
         WHERE status = 'committed' AND operation = 'write';
         INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
         VALUES (126, 'WorkflowProjectionIdentity');",
    )?;
    tx.commit()
}
