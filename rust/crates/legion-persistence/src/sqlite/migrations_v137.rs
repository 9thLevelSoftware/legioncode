use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_mapping_receipts (
        receipt_id TEXT PRIMARY KEY,
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        phase TEXT NOT NULL CHECK(phase IN ('spec','plan')),
        record_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS workflow_board_cli_mapping_heads (
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        phase TEXT NOT NULL CHECK(phase IN ('spec','plan')),
        receipt_id TEXT NOT NULL REFERENCES workflow_board_cli_mapping_receipts(receipt_id),
        PRIMARY KEY(card_id,phase)
    );
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_mapping_receipts_immutable
        BEFORE UPDATE ON workflow_board_cli_mapping_receipts BEGIN SELECT RAISE(ABORT,'CLI mapping receipts are immutable'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(137,'CliAdoptionMappingDraftReceipts');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_retains_immutable_draft_receipts() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
        CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
        INSERT INTO workflow_board_cards VALUES('card');")?;
        super::apply(&conn)?;
        conn.execute("INSERT INTO workflow_board_cli_mapping_receipts VALUES('receipt','card','spec','retained')",[])?;
        conn.execute(
            "INSERT INTO workflow_board_cli_mapping_heads VALUES('card','spec','receipt')",
            [],
        )?;
        super::apply(&conn)?;
        let saved:String=conn.query_row("SELECT record_json FROM workflow_board_cli_mapping_receipts WHERE receipt_id='receipt'",[],|r|r.get(0))?;
        assert_eq!(saved, "retained");
        assert!(
            conn.execute(
                "UPDATE workflow_board_cli_mapping_receipts SET record_json='changed'",
                []
            )
            .is_err()
        );
        Ok(())
    }
}
