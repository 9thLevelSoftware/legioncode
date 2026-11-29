use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS product_integration_ref_journal (
        claim_id TEXT PRIMARY KEY,project_id TEXT NOT NULL,command_id TEXT NOT NULL,
        repository_digest TEXT NOT NULL,target_ref TEXT NOT NULL,request_digest TEXT NOT NULL,
        actor TEXT NOT NULL,session_id TEXT NOT NULL,owner_token_digest TEXT NOT NULL,
        phase TEXT NOT NULL CHECK(phase IN ('claimed','advanced','refChanged','unavailable','inDoubt','reconciled')),
        record_json TEXT NOT NULL,root_path TEXT,UNIQUE(project_id,command_id));
        CREATE TABLE IF NOT EXISTS product_integration_ref_reconciliations (
        claim_id TEXT PRIMARY KEY REFERENCES product_integration_ref_journal(claim_id),
        prior_receipt_json TEXT NOT NULL,record_json TEXT NOT NULL);
        CREATE TRIGGER IF NOT EXISTS product_integration_ref_reconciliation_update BEFORE UPDATE ON product_integration_ref_reconciliations
        BEGIN SELECT RAISE(ABORT,'Integration reconciliation history is immutable'); END;
        CREATE TRIGGER IF NOT EXISTS product_integration_ref_reconciliation_delete BEFORE DELETE ON product_integration_ref_reconciliations
        BEGIN SELECT RAISE(ABORT,'Integration reconciliation history is immutable'); END;
        CREATE UNIQUE INDEX IF NOT EXISTS product_integration_ref_active
        ON product_integration_ref_journal(repository_digest,target_ref) WHERE phase IN ('claimed','inDoubt');
        CREATE TRIGGER IF NOT EXISTS product_integration_ref_identity_immutable BEFORE UPDATE ON product_integration_ref_journal
        WHEN NEW.rowid IS NOT OLD.rowid OR NEW.claim_id IS NOT OLD.claim_id OR NEW.project_id IS NOT OLD.project_id
          OR NEW.command_id IS NOT OLD.command_id OR NEW.repository_digest IS NOT OLD.repository_digest
          OR NEW.target_ref IS NOT OLD.target_ref OR NEW.request_digest IS NOT OLD.request_digest
          OR NEW.actor IS NOT OLD.actor OR NEW.session_id IS NOT OLD.session_id OR NEW.owner_token_digest IS NOT OLD.owner_token_digest OR NEW.root_path IS NOT OLD.root_path
        BEGIN SELECT RAISE(ABORT,'Integration ref claim identity is immutable'); END;
        CREATE TRIGGER IF NOT EXISTS product_integration_ref_settlement_immutable BEFORE UPDATE ON product_integration_ref_journal
        WHEN OLD.phase!='claimed' AND NOT (OLD.phase='inDoubt' AND NEW.phase='reconciled' AND EXISTS(SELECT 1 FROM product_integration_ref_reconciliations r WHERE r.claim_id=OLD.claim_id AND r.prior_receipt_json=OLD.record_json)) BEGIN SELECT RAISE(ABORT,'Integration ref outcome is immutable'); END;
        CREATE TRIGGER IF NOT EXISTS product_integration_ref_delete_immutable BEFORE DELETE ON product_integration_ref_journal
        BEGIN SELECT RAISE(ABORT,'Integration ref history is immutable'); END;
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(151,'ProductIntegrationRefJournal');")
}
