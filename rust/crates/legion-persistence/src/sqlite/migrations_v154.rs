use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_planned_check_claims (
      claim_id TEXT PRIMARY KEY, receipt_id TEXT NOT NULL UNIQUE, card_id TEXT NOT NULL,
      checkout_digest TEXT NOT NULL, owner_token_digest TEXT NOT NULL,
      phase TEXT NOT NULL CHECK(phase IN ('claimed','settled')), record_json TEXT NOT NULL);
      CREATE UNIQUE INDEX IF NOT EXISTS workflow_board_planned_check_active_checkout
      ON workflow_board_planned_check_claims(checkout_digest) WHERE phase='claimed';
      CREATE TRIGGER IF NOT EXISTS workflow_board_planned_check_terminal_immutable
      BEFORE UPDATE ON workflow_board_planned_check_claims WHEN OLD.phase='settled'
      BEGIN SELECT RAISE(ABORT,'Planned Check settlement is immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_planned_check_claim_identity
      BEFORE UPDATE OF claim_id,receipt_id,card_id,checkout_digest,owner_token_digest ON workflow_board_planned_check_claims
      BEGIN SELECT RAISE(ABORT,'Planned Check claim identity is immutable'); END;
      CREATE TRIGGER IF NOT EXISTS workflow_board_planned_check_claim_no_delete
      BEFORE DELETE ON workflow_board_planned_check_claims WHEN OLD.phase='claimed'
      BEGIN SELECT RAISE(ABORT,'Unobserved planned Check claim cannot be deleted'); END;
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(154,'PlannedCheckProcessClaims');")
}
