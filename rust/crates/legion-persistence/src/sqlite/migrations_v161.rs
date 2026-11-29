use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_decision_revision_proposals(project_id TEXT NOT NULL,proposal_id TEXT NOT NULL,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),decision_id TEXT NOT NULL,actor_session TEXT NOT NULL,request_digest TEXT NOT NULL,receipt_json TEXT NOT NULL,PRIMARY KEY(project_id,proposal_id));
CREATE TABLE IF NOT EXISTS workflow_board_decision_revision_settlements(project_id TEXT NOT NULL,command_id TEXT NOT NULL,proposal_id TEXT NOT NULL,actor_session TEXT NOT NULL,request_digest TEXT NOT NULL,receipt_json TEXT NOT NULL,PRIMARY KEY(project_id,command_id),UNIQUE(project_id,proposal_id),FOREIGN KEY(project_id,proposal_id) REFERENCES workflow_board_decision_revision_proposals(project_id,proposal_id));
CREATE INDEX IF NOT EXISTS workflow_board_decision_revision_history ON workflow_board_decision_revision_proposals(project_id,card_id,decision_id);
CREATE TRIGGER IF NOT EXISTS decision_revision_proposal_no_update BEFORE UPDATE ON workflow_board_decision_revision_proposals BEGIN SELECT RAISE(ABORT,'Decision revision proposals are immutable'); END;
CREATE TRIGGER IF NOT EXISTS decision_revision_proposal_no_delete BEFORE DELETE ON workflow_board_decision_revision_proposals BEGIN SELECT RAISE(ABORT,'Decision revision proposals are immutable'); END;
CREATE TRIGGER IF NOT EXISTS decision_revision_settlement_no_update BEFORE UPDATE ON workflow_board_decision_revision_settlements BEGIN SELECT RAISE(ABORT,'Decision revision settlements are immutable'); END;
CREATE TRIGGER IF NOT EXISTS decision_revision_settlement_no_delete BEFORE DELETE ON workflow_board_decision_revision_settlements BEGIN SELECT RAISE(ABORT,'Decision revision settlements are immutable'); END;
INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(161,'ProductDecisionImpactRevision');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::apply;
    use rusqlite::Connection;

    #[test]
    fn decision_revision_migration_is_atomic_replayable_and_immutable() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);CREATE TRIGGER refuse161 BEFORE INSERT ON effect_sql_migrations WHEN NEW.migration_id=161 BEGIN SELECT RAISE(ABORT,'injected');END;")?;
        assert!(apply(&conn).is_err());
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='workflow_board_decision_revision_proposals'",[],|r|r.get::<_,i64>(0))?,0);
        conn.execute_batch("DROP TRIGGER refuse161")?;
        apply(&conn)?;
        apply(&conn)?;
        conn.execute("INSERT INTO workflow_board_cards VALUES('card')", [])?;
        conn.execute("INSERT INTO workflow_board_decision_revision_proposals VALUES('project','proposal','card','decision','private-session','request','{}')",[])?;
        conn.execute("INSERT INTO workflow_board_decision_revision_settlements VALUES('project','settle','proposal','private-session','request','{}')",[])?;
        assert!(
            conn.execute(
                "UPDATE workflow_board_decision_revision_proposals SET receipt_json='changed'",
                []
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "DELETE FROM workflow_board_decision_revision_settlements",
                []
            )
            .is_err()
        );
        Ok(())
    }
}
