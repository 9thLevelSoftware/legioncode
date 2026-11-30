use super::{CardRow, Connection, Origin, Result, blocked, sql, state::Context};
use legion_contracts::workflow_board::WorkflowBoardReviewRemediationQualification as Qualification;
use rusqlite::{OptionalExtension, params};
pub(super) fn valid(
    conn: &Connection,
    card: &CardRow,
    origin: &Origin,
    context: &Context,
    qualification: &Qualification,
) -> Result<()> {
    let review = qualification
        .verification_review_id
        .as_deref()
        .ok_or_else(|| {
            blocked("Fixed confirmation requires a specific subsequent independent native Review")
        })?;
    let subject:Option<String>=conn.query_row("SELECT subject_json FROM workflow_board_review_remediation_review_subjects WHERE review_id=?1 AND card_id=?2",params![review,card.card_id],|r|r.get(0)).optional().map_err(sql)?;
    if subject
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Context>(raw).ok())
        .as_ref()
        != Some(context)
    {
        return Err(blocked(
            "Remediation Review did not inspect this exact accepted governing scope",
        ));
    }
    if review == origin.origin_review_id
        || origin.thread_id.as_deref().is_none_or(str::is_empty)
        || qualification.check_receipt_ids.is_empty()
        || qualification.check_receipt_ids.len() > 32
    {
        return Err(blocked(
            "Fixed confirmation requires a fresh Review and bounded exact native Check evidence",
        ));
    }
    let eligible:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_review_runs r JOIN workflow_board_review_source_captures c ON c.stage_run_id=r.stage_run_id JOIN workflow_board_stage_runs s ON s.id=r.stage_run_id WHERE r.card_id=?1 AND r.id=?2 AND r.status IN ('completed','historical') AND r.verdict='pass' AND r.source_capture_required=1 AND r.snapshot_digest=?3 AND c.snapshot_digest=?3 AND c.source_digest=?4 AND s.card_id=r.card_id AND s.stage='review' AND s.thread_id=r.thread_id AND r.thread_id IS NOT NULL AND r.thread_id IS NOT ?5 AND r.card_revision>(SELECT card_revision FROM workflow_board_review_runs WHERE id=?6))",params![card.card_id,review,context.snapshot_digest,context.source_digest,origin.thread_id,origin.origin_review_id],|r|r.get(0)).map_err(sql)?;
    if !eligible {
        return Err(blocked(
            "Remediation Review is not an exact independent current-source passing receipt",
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for id in &qualification.check_receipt_ids {
        if !ids.insert(id) || id.len() > 256 {
            return Err(blocked(
                "Remediation Check evidence must be distinct exact receipts",
            ));
        }
        let eligible:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_check_receipts r JOIN workflow_board_planned_checks p ON p.card_id=r.card_id AND p.check_id=r.check_id AND p.last_receipt_id=r.id JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id JOIN workflow_board_tasks t ON t.card_id=p.card_id AND t.task_id=p.owner_task_id WHERE r.id=?1 AND r.card_id=?2 AND r.status='passed' AND r.exit_code=0 AND r.invalidated_at IS NULL AND p.status='passed' AND r.snapshot_digest=?3 AND p.product_snapshot_digest=?3 AND r.spec_digest=?4 AND r.plan_digest=?5 AND r.argv_json=p.argv_json AND r.task_id=p.owner_task_id AND c.capture_version=1 AND c.source_digest=?6 AND c.runner_digest IS NOT NULL AND r.card_revision>(SELECT card_revision FROM workflow_board_review_runs WHERE id=?7) AND julianday(r.executed_at)<=(SELECT julianday(completed_at) FROM workflow_board_review_runs WHERE id=?8) AND EXISTS(SELECT 1 FROM json_each(t.verification_commands_json) j WHERE json(j.value)=json(p.argv_json)))",params![id,card.card_id,context.snapshot_digest,card.spec_digest,card.plan_digest,context.source_digest,origin.origin_review_id,review],|r|r.get(0)).map_err(sql)?;
        if !eligible {
            return Err(blocked(
                "Remediation Check is not the latest exact source-bound passed task-contract receipt",
            ));
        }
    }
    Ok(())
}
