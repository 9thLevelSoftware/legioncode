use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_decision_graphs (
        card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        record_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS workflow_board_decision_graph_approvals (
        approval_id TEXT PRIMARY KEY REFERENCES workflow_board_approvals(id) ON DELETE CASCADE,
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        graph_digest TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS workflow_board_decision_graph_resolutions (
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        decision_id TEXT NOT NULL,
        graph_digest TEXT NOT NULL,
        answer_digest TEXT NOT NULL,
        prerequisite_digest TEXT NOT NULL,
        resolution_revision INTEGER NOT NULL,
        invalidated INTEGER NOT NULL DEFAULT 0 CHECK(invalidated IN (0,1)),
        PRIMARY KEY(card_id,decision_id)
    );
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(136,'NativeDecisionPrerequisites');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_retains_native_decision_graph_records() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
            CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
            CREATE TABLE workflow_board_approvals(id TEXT PRIMARY KEY);
            INSERT INTO workflow_board_cards VALUES('card');")?;
        super::apply(&conn)?;
        conn.execute(
            "INSERT INTO workflow_board_decision_graphs VALUES('card','retained graph')",
            [],
        )?;
        super::apply(&conn)?;
        let graph: String = conn.query_row(
            "SELECT record_json FROM workflow_board_decision_graphs WHERE card_id='card'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(graph, "retained graph");
        Ok(())
    }
}
