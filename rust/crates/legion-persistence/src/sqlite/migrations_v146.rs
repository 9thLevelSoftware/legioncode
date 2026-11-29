use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_board_cli_comparison_mappings (
            card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
            manifest_digest TEXT NOT NULL, graph_subject_json TEXT NOT NULL,
            comparisons_json TEXT NOT NULL, mapping_digest TEXT NOT NULL,
            mapping_revision INTEGER NOT NULL, recorded_by TEXT NOT NULL,
            recorded_by_session TEXT NOT NULL, recorded_at TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS workflow_board_cli_comparison_selections (
            card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
            comparison_id TEXT NOT NULL, mapping_digest TEXT NOT NULL,
            option_id TEXT NOT NULL, rationale TEXT NOT NULL,
            answer TEXT NOT NULL, resolution_revision INTEGER NOT NULL,
            recorded_by TEXT NOT NULL, recorded_by_session TEXT NOT NULL,
            recorded_at TEXT NOT NULL, PRIMARY KEY(card_id,comparison_id));
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name)
            VALUES(146,'ExactCliDesignComparisonChoices');",
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_preserves_independent_comparison_choices() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
            CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
            INSERT INTO workflow_board_cards VALUES('card');",
        )?;
        super::apply(&conn)?;
        for id in ["C1", "C2"] {
            conn.execute("INSERT INTO workflow_board_cli_comparison_selections VALUES('card',?1,'mapping','A','human rationale','exact answer',4,'client:human','session','now')",[id])?;
        }
        super::apply(&conn)?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_cli_comparison_selections WHERE card_id='card'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 2);
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; DELETE FROM workflow_board_cards WHERE card_id='card';",
        )?;
        let remaining: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_cli_comparison_selections",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(remaining, 0);
        Ok(())
    }
}
