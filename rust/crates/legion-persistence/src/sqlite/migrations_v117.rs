use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_board_check_source_captures (
            receipt_id TEXT PRIMARY KEY REFERENCES workflow_board_check_receipts(id) ON DELETE CASCADE,
            capture_version INTEGER NOT NULL CHECK (capture_version = 1),
            source_digest TEXT NOT NULL CHECK (source_digest != ''),
            boundary TEXT NOT NULL CHECK (boundary = 'tracked-nonignored-or-bounded-source'),
            captured_at TEXT NOT NULL
        );
        INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
        VALUES (117, 'CheckSourceCapture');",
    )
}
