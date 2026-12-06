use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_verification_output_receipts(
      receipt_id TEXT PRIMARY KEY, claim_id TEXT NOT NULL UNIQUE REFERENCES workflow_board_planned_check_claims(claim_id),
      card_id TEXT NOT NULL, record_json TEXT NOT NULL);
      CREATE INDEX IF NOT EXISTS workflow_board_verification_output_card ON workflow_board_verification_output_receipts(card_id);
      CREATE TRIGGER IF NOT EXISTS workflow_board_verification_output_immutable_update BEFORE UPDATE ON workflow_board_verification_output_receipts
      BEGIN SELECT RAISE(ABORT,'Verification output receipts are immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_verification_output_immutable_delete BEFORE DELETE ON workflow_board_verification_output_receipts
      BEGIN SELECT RAISE(ABORT,'Verification output receipts are immutable'); END;
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(155,'ExactVerificationOutputReceipts');")
}
