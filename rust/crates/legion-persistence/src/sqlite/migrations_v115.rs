//! Migration 115 (`HarnessWorkbench`): Four-Layer Harness & Loop Workbench tables and indexes.

use rusqlite::Connection;

use super::schema_workbench::apply_workbench_schema;

/// Applies Migration 115 idempotently and records it in `effect_sql_migrations`.
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    apply_workbench_schema(conn)?;
    conn.execute(
        "INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name) VALUES (115, 'HarnessWorkbench')",
        [],
    )?;
    Ok(())
}
