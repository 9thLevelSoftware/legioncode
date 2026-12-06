use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_source_revision_proposals (
      proposal_id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),
      actor_session TEXT NOT NULL, proposal_json TEXT NOT NULL);
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_proposal_no_update BEFORE UPDATE ON workflow_board_cli_source_revision_proposals
      BEGIN SELECT RAISE(ABORT,'CLI source proposal is immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_proposal_no_delete BEFORE DELETE ON workflow_board_cli_source_revision_proposals
      BEGIN SELECT RAISE(ABORT,'CLI source proposal is immutable'); END;
      CREATE TABLE IF NOT EXISTS workflow_board_cli_source_reviews (
      command_id TEXT PRIMARY KEY, proposal_id TEXT NOT NULL UNIQUE,
      card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),
      actor_session TEXT NOT NULL, receipt_json TEXT NOT NULL);
      CREATE INDEX IF NOT EXISTS workflow_board_cli_source_review_card ON workflow_board_cli_source_reviews(card_id);
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_review_no_update BEFORE UPDATE ON workflow_board_cli_source_reviews
      BEGIN SELECT RAISE(ABORT,'CLI source review is immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_review_no_delete BEFORE DELETE ON workflow_board_cli_source_reviews
      BEGIN SELECT RAISE(ABORT,'CLI source review is immutable'); END;
      CREATE TABLE IF NOT EXISTS workflow_board_cli_source_epochs (
      card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id),
      review_command_id TEXT NOT NULL UNIQUE REFERENCES workflow_board_cli_source_reviews(command_id));
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(157,'CliTitleSourceReview');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_review_migration_is_atomic_and_replayable() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY); INSERT INTO workflow_board_cards VALUES('retained-card'); CREATE TRIGGER fail_source_review_migration BEFORE INSERT ON effect_sql_migrations WHEN NEW.migration_id=157 BEGIN SELECT RAISE(ABORT,'injected157'); END;")?;
        assert!(apply(&conn).is_err());
        let objects: u64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name LIKE 'workflow_board_cli_source_%'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(objects, 0);
        let retained: String =
            conn.query_row("SELECT card_id FROM workflow_board_cards", [], |r| r.get(0))?;
        assert_eq!(retained, "retained-card");
        conn.execute_batch("DROP TRIGGER fail_source_review_migration;")?;
        apply(&conn)?;
        apply(&conn)?;
        let head: i64 = conn.query_row(
            "SELECT max(migration_id) FROM effect_sql_migrations",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(head, 157);
        Ok(())
    }
}
