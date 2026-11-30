use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_review_runs') WHERE name='source_capture_required')",[],|row|row.get(0))?;
    if !present {
        tx.execute_batch("ALTER TABLE workflow_board_review_runs ADD COLUMN source_capture_required INTEGER NOT NULL DEFAULT 0 CHECK(source_capture_required IN (0,1));")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_review_source_captures(stage_run_id TEXT PRIMARY KEY REFERENCES workflow_board_stage_runs(id) ON DELETE CASCADE,capture_version INTEGER NOT NULL CHECK(capture_version=1),source_digest TEXT NOT NULL CHECK(source_digest!=''),snapshot_digest TEXT NOT NULL CHECK(snapshot_digest!=''),boundary TEXT NOT NULL CHECK(boundary='tracked-nonignored-or-bounded-source'),captured_at TEXT NOT NULL); INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(122,'ReviewSourceCapture');")?;
    tx.commit()
}
