use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS product_release_native_checks (
        project_id TEXT NOT NULL,
        candidate_id TEXT NOT NULL,
        criterion_id TEXT NOT NULL,
        command_id TEXT NOT NULL,
        request_digest TEXT NOT NULL,
        checkout_digest TEXT NOT NULL,
        phase TEXT NOT NULL CHECK(phase IN ('claimed','settled','completed')),
        receipt_json TEXT NOT NULL,
        PRIMARY KEY(project_id,command_id)
    );
    CREATE INDEX IF NOT EXISTS release_native_check_candidate ON product_release_native_checks(project_id,candidate_id);
    CREATE UNIQUE INDEX IF NOT EXISTS release_native_check_unresolved_checkout ON product_release_native_checks(checkout_digest) WHERE phase='claimed';
    CREATE TRIGGER IF NOT EXISTS release_native_check_settled_immutable BEFORE UPDATE ON product_release_native_checks WHEN OLD.phase IN ('settled','completed') BEGIN SELECT RAISE(ABORT,'Settled native Check receipts are immutable'); END;
    CREATE TRIGGER IF NOT EXISTS release_native_check_scope_immutable BEFORE UPDATE ON product_release_native_checks WHEN OLD.project_id<>NEW.project_id OR OLD.candidate_id<>NEW.candidate_id OR OLD.criterion_id<>NEW.criterion_id OR OLD.command_id<>NEW.command_id OR OLD.request_digest<>NEW.request_digest OR OLD.checkout_digest<>NEW.checkout_digest BEGIN SELECT RAISE(ABORT,'Native Check claim scope is immutable'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(140,'CandidateNativeCheckReceipts');")
}
