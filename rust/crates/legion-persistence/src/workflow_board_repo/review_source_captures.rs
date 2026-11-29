//! Immutable source endpoint captured before native Review dispatch.
use super::{WorkflowBoardRepoError, require_non_empty};
use rusqlite::{Connection, OptionalExtension, params};
#[derive(Debug, PartialEq, Eq)]
pub struct ReviewSourceCapture {
    pub source_digest: String,
    pub snapshot_digest: String,
}
pub fn get_review_source_capture(
    conn: &Connection,
    stage: &str,
) -> Result<Option<ReviewSourceCapture>, WorkflowBoardRepoError> {
    conn.query_row("SELECT source_digest,snapshot_digest FROM workflow_board_review_source_captures WHERE stage_run_id=?1",[stage],|row|Ok(ReviewSourceCapture{source_digest:row.get(0)?,snapshot_digest:row.get(1)?})).optional().map_err(|source|WorkflowBoardRepoError::Sqlite{operation:"read_review_source_capture",source})
}
pub fn record_review_source_capture(
    conn: &Connection,
    stage: &str,
    source_digest: &str,
    snapshot_digest: &str,
    now: &str,
) -> Result<(), WorkflowBoardRepoError> {
    for (name, value) in [
        ("stage", stage),
        ("source digest", source_digest),
        ("snapshot digest", snapshot_digest),
        ("capture time", now),
    ] {
        require_non_empty(value, name)?;
    }
    conn.execute("INSERT OR IGNORE INTO workflow_board_review_source_captures(stage_run_id,capture_version,source_digest,snapshot_digest,boundary,captured_at) SELECT id,1,?2,?3,'tracked-nonignored-or-bounded-source',?4 FROM workflow_board_stage_runs WHERE id=?1 AND stage='review'",params![stage,source_digest,snapshot_digest,now]).map_err(|source|WorkflowBoardRepoError::Sqlite{operation:"record_review_source_capture",source})?;
    if get_review_source_capture(conn, stage)?
        != Some(ReviewSourceCapture {
            source_digest: source_digest.into(),
            snapshot_digest: snapshot_digest.into(),
        })
    {
        return Err(WorkflowBoardRepoError::PreconditionFailed(
            "Review capture is immutable or stage is not a Review run; start a fresh Review".into(),
        ));
    }
    Ok(())
}
pub fn has_current_review_source_captures(
    conn: &Connection,
    card: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_review_runs WHERE card_id=?1 AND status='completed' AND source_capture_required=1)",[card],|row|row.get(0)).map_err(sql_error("has_current_review_source_capture"))
}
pub fn reconcile_review_source_captures(
    conn: &Connection,
    card: &str,
    current: Option<&str>,
    reason: &str,
    now: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    let tx = super::WriteTx::begin(conn)?;
    super::review_remediation::invalidate_source(conn, card, current)?;
    let changed=conn.execute("UPDATE workflow_board_review_runs SET status='stale',verdict='stale',stale_reason=?3,updated_at=?4 WHERE card_id=?1 AND status='completed' AND source_capture_required=1 AND (?2 IS NULL OR NOT EXISTS(SELECT 1 FROM workflow_board_review_source_captures c WHERE c.stage_run_id=workflow_board_review_runs.stage_run_id AND c.capture_version=1 AND c.source_digest=?2))",params![card,current,reason,now]).map_err(sql_error("stale_review_source_capture"))?>0;
    if changed {
        conn.execute("UPDATE workflow_board_review_findings SET status='stale',updated_at=?3 WHERE card_id=?1 AND status IN ('open','resolved') AND review_run_id IN (SELECT id FROM workflow_board_review_runs WHERE card_id=?1 AND status='stale' AND stale_reason=?2)",params![card,reason,now]).map_err(sql_error("stale_review_source_findings"))?;
        conn.execute("UPDATE workflow_board_ac_evidence SET status='stale',stale_reason=?2,updated_at=?3 WHERE card_id=?1 AND status IN ('pass','fail','not_applicable')",params![card,reason,now]).map_err(sql_error("stale_review_source_acceptance"))?;
        super::invalidation::stale_approvals_for_gates(conn, card, &["delivery"], reason, now)?;
    }
    tx.commit()?;
    Ok(changed)
}
fn sql_error(operation: &'static str) -> impl FnOnce(rusqlite::Error) -> WorkflowBoardRepoError {
    move |source| WorkflowBoardRepoError::Sqlite { operation, source }
}
