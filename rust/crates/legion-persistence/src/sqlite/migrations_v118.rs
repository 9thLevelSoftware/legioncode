use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let present: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('workflow_board_cards') WHERE name = 'system_design_required')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        conn.execute_batch(
            "ALTER TABLE workflow_board_cards ADD COLUMN system_design_required INTEGER NOT NULL DEFAULT 0 CHECK (system_design_required IN (0, 1));",
        )?;
    }
    conn.execute_batch(
        "INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name) VALUES (118, 'GreenfieldDesignRequirement');",
    )
}
