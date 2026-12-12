//! Durable scheduled-task execution claims and settlement.

use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS scheduled_task_executions (
            execution_id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            occurrence_key TEXT NOT NULL UNIQUE,
            command_id TEXT NOT NULL,
            thread_id TEXT NOT NULL,
            run_id TEXT,
            status TEXT NOT NULL,
            error TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            task_json TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS scheduled_task_executions_pending
            ON scheduled_task_executions(status, task_id);
        CREATE INDEX IF NOT EXISTS scheduled_task_executions_run
            ON scheduled_task_executions(run_id);
        CREATE TABLE IF NOT EXISTS scheduled_task_mutation_receipts (
            command_id TEXT PRIMARY KEY,
            request_json TEXT NOT NULL,
            response_json TEXT NOT NULL
        );
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name)
            VALUES (163,'ScheduledTaskExecutions');",
    )?;
    tx.commit()
}
