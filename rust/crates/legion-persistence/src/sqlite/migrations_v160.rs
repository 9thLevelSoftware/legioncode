use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_decision_probe_receipts(project_id TEXT NOT NULL,command_id TEXT NOT NULL,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),decision_id TEXT NOT NULL,actor_session TEXT NOT NULL,request_digest TEXT NOT NULL,root_binding TEXT NOT NULL,receipt_json TEXT NOT NULL,PRIMARY KEY(project_id,command_id));
 CREATE INDEX IF NOT EXISTS workflow_board_decision_probe_history ON workflow_board_decision_probe_receipts(card_id,decision_id);
 CREATE TRIGGER IF NOT EXISTS workflow_board_decision_probe_no_update BEFORE UPDATE ON workflow_board_decision_probe_receipts BEGIN SELECT RAISE(ABORT,'Decision probe receipts are immutable'); END;
 CREATE TRIGGER IF NOT EXISTS workflow_board_decision_probe_no_delete BEFORE DELETE ON workflow_board_decision_probe_receipts BEGIN SELECT RAISE(ABORT,'Decision probe receipts are immutable'); END;
 INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(160,'DecisionInvestigationProbe');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decision_probe_migration_rolls_back_then_preserves_immutable_receipts()
    -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);CREATE TRIGGER refuse160 BEFORE INSERT ON effect_sql_migrations WHEN NEW.migration_id=160 BEGIN SELECT RAISE(ABORT,'injected');END;")?;
        assert!(apply(&conn).is_err());
        let count:i64=conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='workflow_board_decision_probe_receipts'",[],|r|r.get(0))?;
        assert_eq!(count, 0);
        conn.execute_batch("DROP TRIGGER refuse160;")?;
        apply(&conn)?;
        apply(&conn)?;
        conn.execute("INSERT INTO workflow_board_cards VALUES('card')", [])?;
        conn.execute("INSERT INTO workflow_board_decision_probe_receipts VALUES('project','command','card','decision','private-session','request','root','{}')",[])?;
        assert!(
            conn.execute(
                "UPDATE workflow_board_decision_probe_receipts SET receipt_json='different'",
                []
            )
            .is_err()
        );
        assert!(
            conn.execute("DELETE FROM workflow_board_decision_probe_receipts", [])
                .is_err()
        );
        Ok(())
    }
}
