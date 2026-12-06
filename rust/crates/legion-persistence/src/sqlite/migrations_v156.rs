use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_title_reconciliations (
      command_id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),
      accepted_revision INTEGER NOT NULL, accepted_by_session TEXT NOT NULL, receipt_json TEXT NOT NULL);
      CREATE INDEX IF NOT EXISTS workflow_board_cli_title_reconciliation_card ON workflow_board_cli_title_reconciliations(card_id);
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_title_reconciliation_no_update BEFORE UPDATE ON workflow_board_cli_title_reconciliations
      BEGIN SELECT RAISE(ABORT,'CLI title reconciliation is immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_cli_title_reconciliation_no_delete BEFORE DELETE ON workflow_board_cli_title_reconciliations
      BEGIN SELECT RAISE(ABORT,'CLI title reconciliation is immutable'); END;
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(156,'CliTitleReconciliation');")?;
    tx.commit()
}
