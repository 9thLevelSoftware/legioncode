use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_testing_order_starts (
        stage_run_id TEXT PRIMARY KEY REFERENCES workflow_board_stage_runs(id) ON DELETE CASCADE,
        card_id TEXT NOT NULL, task_id TEXT NOT NULL, capture_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS workflow_board_testing_order_checks (
        receipt_id TEXT PRIMARY KEY REFERENCES workflow_board_check_receipts(id) ON DELETE CASCADE,
        stage_run_id TEXT NOT NULL REFERENCES workflow_board_testing_order_starts(stage_run_id) ON DELETE CASCADE,
        phase TEXT NOT NULL CHECK(phase IN ('red','green','unqualified')), capture_json TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS workflow_board_testing_order_stage_phase ON workflow_board_testing_order_checks(stage_run_id,phase);
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(135,'OrderedNativeCheckEvidence');")?;
    tx.commit()
}
