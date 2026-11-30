use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_review_remediation_review_subjects (
        review_id TEXT PRIMARY KEY REFERENCES workflow_board_review_runs(id),card_id TEXT NOT NULL,subject_json TEXT NOT NULL);
        CREATE TRIGGER IF NOT EXISTS review_remediation_review_subject_immutable BEFORE UPDATE ON workflow_board_review_remediation_review_subjects
        BEGIN SELECT RAISE(ABORT,'Original Review scope is immutable'); END;
        CREATE TABLE IF NOT EXISTS workflow_board_review_remediation_obligations (
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),finding_id TEXT NOT NULL,
        origin_review_id TEXT NOT NULL,record_json TEXT NOT NULL,PRIMARY KEY(card_id,finding_id));
        CREATE TABLE IF NOT EXISTS workflow_board_review_remediation_qualifications (
        qualification_id TEXT PRIMARY KEY,card_id TEXT NOT NULL,finding_id TEXT NOT NULL,command_id TEXT NOT NULL,
        request_digest TEXT NOT NULL,record_json TEXT NOT NULL,invalidated INTEGER NOT NULL DEFAULT 0 CHECK(invalidated IN(0,1)),
        UNIQUE(card_id,command_id),FOREIGN KEY(card_id,finding_id) REFERENCES workflow_board_review_remediation_obligations(card_id,finding_id));
        CREATE TABLE IF NOT EXISTS workflow_board_review_remediation_heads (
        card_id TEXT NOT NULL,finding_id TEXT NOT NULL,qualification_id TEXT NOT NULL REFERENCES workflow_board_review_remediation_qualifications(qualification_id),PRIMARY KEY(card_id,finding_id));
        CREATE TRIGGER IF NOT EXISTS review_remediation_origin_immutable BEFORE UPDATE ON workflow_board_review_remediation_obligations
        BEGIN SELECT RAISE(ABORT,'Original finding obligations are immutable'); END;
        CREATE TRIGGER IF NOT EXISTS review_remediation_receipt_immutable BEFORE UPDATE ON workflow_board_review_remediation_qualifications
        WHEN NEW.qualification_id IS NOT OLD.qualification_id OR NEW.card_id IS NOT OLD.card_id OR NEW.finding_id IS NOT OLD.finding_id
        OR NEW.command_id IS NOT OLD.command_id OR NEW.request_digest IS NOT OLD.request_digest OR NEW.record_json IS NOT OLD.record_json
        OR NEW.invalidated<OLD.invalidated BEGIN SELECT RAISE(ABORT,'Remediation qualification evidence is immutable'); END;
        INSERT OR IGNORE INTO workflow_board_review_remediation_obligations(card_id,finding_id,origin_review_id,record_json)
        SELECT f.card_id,f.id,f.review_run_id,json_object('schemaVersion',1,'findingId',f.id,'originReviewId',f.review_run_id,
        'summary',f.message,'severity',f.severity,'findingJson',json_object('id',f.id,'severity',f.severity,'criterionId',f.criterion_id,'filePath',f.file_path,'line',f.line,'message',f.message),
        'sourceDigest',c.source_digest,'snapshotDigest',r.snapshot_digest,'specDigest',NULL,'planDigest',NULL,'tasksDigest',NULL,'threadId',r.thread_id,
        'recoveryReason','Original governing approval identity was not recorded; explicitly requalify this native finding against current accepted scope')
        FROM workflow_board_review_findings f JOIN workflow_board_review_runs r ON r.id=f.review_run_id JOIN workflow_board_cards card ON card.card_id=f.card_id
        LEFT JOIN workflow_board_review_source_captures c ON c.stage_run_id=r.stage_run_id
        WHERE r.source_capture_required=1 AND r.status!='historical' AND f.status IN('open','resolved','stale')
        AND NOT(f.status='resolved' AND f.disposition IN('dismiss','accept_risk') AND length(trim(COALESCE(f.resolution_note,'')))>0 AND r.status='completed' AND r.snapshot_digest=card.product_snapshot_digest AND c.source_digest IS NOT NULL);
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(152,'WorkflowBoardReviewRemediation');")
}
