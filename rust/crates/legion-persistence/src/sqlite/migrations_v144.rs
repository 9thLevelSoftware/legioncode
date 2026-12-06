use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_delivery_commit_proofs (
      receipt_id TEXT PRIMARY KEY REFERENCES workflow_board_delivery_receipts(id) ON DELETE CASCADE,
      proof_version INTEGER NOT NULL CHECK(proof_version=1),
      boundary TEXT NOT NULL CHECK(boundary='raw-git-tree-endpoints-v1'),
      commit_sha TEXT NOT NULL,snapshot_digest TEXT NOT NULL,source_digest TEXT NOT NULL);
      CREATE TRIGGER IF NOT EXISTS delivery_commit_proofs_immutable BEFORE UPDATE ON workflow_board_delivery_commit_proofs BEGIN SELECT RAISE(ABORT,'Accepted commit proofs are immutable'); END;
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(144,'VerifiedAcceptedCommitEndpoints');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn migration_never_upgrades_history_and_preserves_immutable_native_proof()
    -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE workflow_board_delivery_receipts(id TEXT PRIMARY KEY); INSERT INTO workflow_board_delivery_receipts VALUES('legacy'),('native');")?;
        super::apply(&conn)?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_delivery_commit_proofs",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 0);
        conn.execute("INSERT INTO workflow_board_delivery_commit_proofs VALUES('native',1,'raw-git-tree-endpoints-v1','commit','snapshot','source')",[])?;
        super::apply(&conn)?;
        assert!(
            conn.execute(
                "UPDATE workflow_board_delivery_commit_proofs SET source_digest='changed'",
                []
            )
            .is_err()
        );
        assert!(conn.execute("INSERT INTO workflow_board_delivery_commit_proofs VALUES('missing',1,'raw-git-tree-endpoints-v1','commit','snapshot','source')",[]).is_err());
        let count:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_delivery_commit_proofs WHERE receipt_id='native' AND source_digest='source'",[],|row|row.get(0))?;
        assert_eq!(count, 1);
        Ok(())
    }
}
