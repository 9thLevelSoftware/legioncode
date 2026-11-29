use super::{WorkflowBoardRepoError, types::CardRow};
use rusqlite::{Connection, params};
type Result<T> = std::result::Result<T, WorkflowBoardRepoError>;
fn sql(source: rusqlite::Error) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::Sqlite {
        operation: "check_observation",
        source,
    }
}
fn invalid() -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::PreconditionFailed("Check observation requires every approved linked check's current passing native receipt, captured source and runner, and selected-method epoch".into())
}
pub fn requires_authenticated_claim(
    conn: &Connection,
    card: &str,
    criterion: &str,
) -> Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2 AND json_extract(acceptance_procedure_json,'$.expectedObservation.kind')='checkObservation')",params![card,criterion],|row|row.get(0)).map_err(sql)
}
pub(super) fn invalidate_linked_claim(conn: &Connection, card: &str, check: &str) -> Result<()> {
    conn.execute("UPDATE workflow_board_ac_evidence SET status='pending',observed_procedure_digest=NULL,observed_boundary=NULL,observation_note=NULL,observed_by=NULL,observed_at=NULL,applicability_observation=NULL WHERE card_id=?1 AND method='automated' AND json_extract(acceptance_procedure_json,'$.expectedObservation.kind')='checkObservation' AND EXISTS(SELECT 1 FROM json_each(check_ids_json) WHERE value=?2)",params![card,check]).map_err(sql)?;
    Ok(())
}
pub(super) fn validate_checks(conn: &Connection, card: &CardRow, criterion: &str) -> Result<()> {
    let raw:String=conn.query_row("SELECT check_ids_json FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2",params![card.card_id,criterion],|row|row.get(0)).map_err(sql)?;
    let ids: Vec<String> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if ids.is_empty()
        || !super::method_catalog::checks_current(conn, &card.card_id, criterion, &raw)?
    {
        return Err(invalid());
    }
    for id in ids {
        super::method_catalog::validate_check_selection(conn, &card.card_id, &id)?;
        let valid:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_planned_checks p JOIN workflow_board_check_receipts r ON r.id=p.last_receipt_id AND r.card_id=p.card_id AND r.check_id=p.check_id JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id AND c.capture_version=1 WHERE p.card_id=?1 AND p.check_id=?2 AND p.status='passed' AND r.status='passed' AND r.exit_code=0 AND p.argv_json=r.argv_json AND p.product_snapshot_digest=?3 AND r.snapshot_digest=?3 AND r.plan_digest=?4 AND r.spec_digest=?5 AND length(trim(c.source_digest))>0 AND length(trim(c.runner_digest))>0)",params![card.card_id,id,card.product_snapshot_digest,card.plan_digest,card.spec_digest],|row|row.get(0)).map_err(sql)?;
        if !valid {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn validate_reference(
    conn: &Connection,
    card: &str,
    criterion: &str,
    reference: Option<&str>,
) -> Result<()> {
    let reference = reference
        .filter(|value| !value.is_empty() && value.len() <= 8192)
        .ok_or_else(invalid)?;
    let receipt = reference.strip_prefix("check:").unwrap_or(reference);
    let current:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_ac_evidence a JOIN json_each(a.check_ids_json) linked JOIN workflow_board_planned_checks p ON p.card_id=a.card_id AND p.check_id=linked.value WHERE a.card_id=?1 AND a.criterion_id=?2 AND p.last_receipt_id=?3)",params![card,criterion,receipt],|row|row.get(0)).map_err(sql)?;
    if !current {
        return Err(WorkflowBoardRepoError::PreconditionFailed("Check-observation N/A requires an exact current linked receipt ID or check:<receiptId>".into()));
    }
    Ok(())
}
