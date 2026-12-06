use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_immutable_check_inputs (
        receipt_id TEXT PRIMARY KEY REFERENCES workflow_board_check_receipts(id) ON DELETE CASCADE,
        candidate_path TEXT NOT NULL,
        candidate_digest TEXT NOT NULL,
        sandbox_digest TEXT NOT NULL
    );
    CREATE TRIGGER IF NOT EXISTS workflow_board_immutable_check_inputs_immutable
      BEFORE UPDATE ON workflow_board_immutable_check_inputs BEGIN SELECT RAISE(ABORT,'Immutable input receipts cannot change'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(138,'ImmutableCopiedCheckInputs');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_retains_immutable_input_receipts() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
            CREATE TABLE workflow_board_check_receipts(id TEXT PRIMARY KEY);
            INSERT INTO workflow_board_check_receipts VALUES('receipt');",
        )?;
        super::apply(&conn)?;
        conn.execute("INSERT INTO workflow_board_immutable_check_inputs VALUES('receipt','probe.py','source','sandbox')",[])?;
        super::apply(&conn)?;
        let saved:String=conn.query_row("SELECT candidate_digest FROM workflow_board_immutable_check_inputs WHERE receipt_id='receipt'",[],|row|row.get(0))?;
        assert_eq!(saved, "source");
        assert!(
            conn.execute(
                "UPDATE workflow_board_immutable_check_inputs SET candidate_digest='changed'",
                []
            )
            .is_err()
        );
        assert!(conn.execute("INSERT INTO workflow_board_immutable_check_inputs VALUES('absent','probe.py','source','sandbox')",[]).is_err());
        Ok(())
    }
}
