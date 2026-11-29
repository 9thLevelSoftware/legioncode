use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_spec_mapping_confirmations (
        receipt_id TEXT PRIMARY KEY REFERENCES workflow_board_cli_mapping_receipts(receipt_id),
        receipt_digest TEXT NOT NULL,
        manifest_digest TEXT NOT NULL
    );
    CREATE TRIGGER IF NOT EXISTS cli_spec_mapping_confirmation_immutable BEFORE UPDATE ON workflow_board_cli_spec_mapping_confirmations BEGIN SELECT RAISE(ABORT,'Spec mapping confirmations are immutable'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(139,'ConfirmedCliSpecMappings');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_retains_immutable_confirmations() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
        CREATE TABLE workflow_board_cli_mapping_receipts(receipt_id TEXT PRIMARY KEY);
        INSERT INTO workflow_board_cli_mapping_receipts VALUES('receipt');")?;
        super::apply(&conn)?;
        conn.execute("INSERT INTO workflow_board_cli_spec_mapping_confirmations VALUES('receipt','exact-receipt','exact-manifest')",[])?;
        super::apply(&conn)?;
        let digest:String=conn.query_row("SELECT manifest_digest FROM workflow_board_cli_spec_mapping_confirmations WHERE receipt_id='receipt'",[],|r|r.get(0))?;
        assert_eq!(digest, "exact-manifest");
        assert!(conn.execute("UPDATE workflow_board_cli_spec_mapping_confirmations SET manifest_digest='changed'",[]).is_err());
        Ok(())
    }
}
