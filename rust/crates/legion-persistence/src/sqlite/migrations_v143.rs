use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_method_completions (
        receipt_id TEXT PRIMARY KEY,
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        record_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS workflow_board_cli_method_completion_heads (
        card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        receipt_id TEXT NOT NULL REFERENCES workflow_board_cli_method_completions(receipt_id)
    );
    CREATE TRIGGER IF NOT EXISTS cli_method_completion_immutable BEFORE UPDATE ON workflow_board_cli_method_completions BEGIN SELECT RAISE(ABORT,'CLI method completions are immutable'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(143,'CliMethodNativeCompletion');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_preserves_immutable_method_completion() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
        CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
        INSERT INTO workflow_board_cards VALUES('card');")?;
        super::apply(&conn)?;
        conn.execute(
            "INSERT INTO workflow_board_cli_method_completions VALUES('receipt','card','retained')",
            [],
        )?;
        conn.execute(
            "INSERT INTO workflow_board_cli_method_completion_heads VALUES('card','receipt')",
            [],
        )?;
        super::apply(&conn)?;
        let record:String=conn.query_row("SELECT record_json FROM workflow_board_cli_method_completions WHERE receipt_id='receipt'",[],|r|r.get(0))?;
        assert_eq!(record, "retained");
        assert!(
            conn.execute(
                "UPDATE workflow_board_cli_method_completions SET record_json='changed'",
                []
            )
            .is_err()
        );
        Ok(())
    }
}
