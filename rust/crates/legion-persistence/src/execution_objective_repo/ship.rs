use legion_contracts::workflow_board::objective::{
    ExecutionObjective, ExecutionObjectiveStatus, ObjectiveAcceptedChange,
};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{
    Result, WriteTx, get_objective, invalid, next_ready, outstanding, save, stop, validate_scope,
};

pub fn settle(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
    validate: impl FnOnce(&Connection, &ExecutionObjective, &[ObjectiveAcceptedChange]) -> Result<()>,
) -> Result<Option<String>> {
    let tx = WriteTx::begin(conn)?;
    let mut objective = get_objective(conn, id)?;
    if objective.status != ExecutionObjectiveStatus::Running
        || objective.release_integration.is_some()
        || objective.wait_for_change_acceptance != Some(true)
        || objective
            .verification
            .as_ref()
            .is_some_and(|gate| gate.receipt_id.is_none())
        || objective
            .review
            .as_ref()
            .is_some_and(|gate| gate.review_id.is_none())
        || !objective.pending_reviews.is_empty()
        || outstanding(conn, &objective)?.is_some()
        || !matches!(next_ready(conn, &objective), Ok(None))
    {
        return Ok(None);
    }
    let evidence = validate_scope(conn, &objective, environment, now)
        .and_then(|()| accepted_changes(conn, &objective))
        .and_then(|changes| {
            validate(conn, &objective, &changes)?;
            Ok(changes)
        });
    match evidence {
        Ok(changes) => {
            objective.accepted_changes = changes;
            objective.status = ExecutionObjectiveStatus::ExecutionComplete;
            objective.revision += 1;
            save(conn, &objective)?;
        }
        Err(error) => stop(conn, &mut objective, error.to_string())?,
    }
    tx.commit()?;
    Ok(Some(objective.project_id))
}

pub(super) fn accepted_changes(
    conn: &Connection,
    objective: &ExecutionObjective,
) -> Result<Vec<ObjectiveAcceptedChange>> {
    let mut selected = std::collections::BTreeSet::new();
    objective.tasks.iter().filter(|task| selected.insert(task.card_id.as_str())).map(|task| {
        conn.query_row(
            "SELECT receipt.id, approval.id, receipt.product_snapshot_digest
             FROM workflow_board_cards card
             JOIN workflow_board_delivery_receipts receipt ON receipt.card_id=card.card_id
             JOIN workflow_board_approvals approval ON approval.id=receipt.approval_id AND approval.card_id=card.card_id
             JOIN workflow_board_approvals plan ON plan.id=?2 AND plan.card_id=card.card_id
             WHERE card.card_id=?1 AND card.project_id=?3 AND card.archived_at IS NULL
             AND receipt.status IN ('shipped','valid') AND receipt.invalidated_at IS NULL
             AND approval.gate='delivery' AND approval.status='valid'
             AND plan.gate='plan' AND plan.status='valid' AND receipt.card_revision>plan.revision
             AND approval.revision=receipt.card_revision
             AND approval.product_snapshot_digest=receipt.product_snapshot_digest
             AND approval.plan_digest=plan.plan_digest AND receipt.plan_digest=plan.plan_digest
             AND receipt.spec_digest=card.spec_digest AND receipt.tasks_digest=card.tasks_digest
             AND json_type(approval.metadata_json,'$.approvedSession')='text'
             AND json_extract(approval.metadata_json,'$.approvedSession') <> ''
             ORDER BY receipt.card_revision DESC, receipt.id DESC LIMIT 1",
            params![task.card_id, task.approval_id, objective.project_id],
            |row| Ok(ObjectiveAcceptedChange {
                card_id: task.card_id.clone(), receipt_id: row.get(0)?, approval_id: row.get(1)?, snapshot_digest: row.get(2)?,
            }),
        ).optional()?.ok_or_else(|| invalid(format!(
            "Accept the current change on card {} in Ship, then resume continuation.", task.card_id,
        )))
    }).collect()
}
