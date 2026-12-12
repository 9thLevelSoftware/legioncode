//! Select legacy captures without replaying every streaming event.
use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS checkpoint_history_by_thread
            ON orchestration_events(stream_id, sequence)
            WHERE event_type = 'checkpoint.captured';
         INSERT OR IGNORE INTO effect_sql_migrations(migration_id, name)
            VALUES (164, 'CheckpointHistoryIndex');",
    )?;
    tx.commit()
}
