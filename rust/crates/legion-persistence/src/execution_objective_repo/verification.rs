use legion_contracts::workflow_board::is_valid_argv_command;
use legion_contracts::workflow_board::objective::{
    AuthorizeExecutionObjectiveInput, ExecutionObjective, ObjectiveVerification,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256;
use crate::workflow_board_repo::{effective_execute_plan_approval, get_card_planning_detail};

use super::{Result, invalid, repo};

pub(super) fn bind(
    conn: &Connection,
    input: &AuthorizeExecutionObjectiveInput,
) -> Result<Option<ObjectiveVerification>> {
    let Some(request) = &input.verification else {
        return Ok(None);
    };
    if !input.card_ids.contains(&request.card_id) {
        return Err(invalid(
            "The verification check must belong to a selected card.",
        ));
    }
    let planning = get_card_planning_detail(conn, &request.card_id).map_err(repo)?;
    let approval = effective_execute_plan_approval(false, &planning.card_detail.approvals)
        .ok_or_else(|| {
            invalid("The verification check must belong to a current native Plan approval.")
        })?;
    let check = planning
        .planned_checks
        .iter()
        .find(|check| check.check_id == request.check_id)
        .ok_or_else(|| {
            invalid("The verification check does not exist in the selected card's Plan.")
        })?;
    let argv: Vec<String> = serde_json::from_str(&check.argv_json)?;
    if !is_valid_argv_command(&argv) {
        return Err(invalid(
            "The verification check must be an approved argv command.",
        ));
    }
    Ok(Some(ObjectiveVerification {
        automatic: request.automatic,
        dispatch_claim: None,
        card_id: request.card_id.clone(),
        check_id: request.check_id.clone(),
        approval_id: approval.id.clone(),
        argv_digest: compute_prefixed_sha256(check.argv_json.as_bytes()),
        authorized_card_revision: planning.card_detail.card.revision,
        receipt_id: None,
    }))
}

pub struct VerificationEvidence {
    pub id: String,
    pub program: String,
    pub snapshot_digest: String,
    pub source_digest: String,
    pub runner_digest: String,
}

pub fn current_evidence(
    conn: &Connection,
    objective: &ExecutionObjective,
    gate: &ObjectiveVerification,
) -> Result<VerificationEvidence> {
    let planning = get_card_planning_detail(conn, &gate.card_id).map_err(repo)?;
    effective_execute_plan_approval(false, &planning.card_detail.approvals)
        .filter(|approval| approval.id == gate.approval_id)
        .ok_or_else(|| {
            invalid("The verification check's Plan approval changed; authorize a new objective.")
        })?;
    let check = planning
        .planned_checks
        .iter()
        .find(|check| {
            check.check_id == gate.check_id
                && compute_prefixed_sha256(check.argv_json.as_bytes()) == gate.argv_digest
        })
        .ok_or_else(|| {
            invalid("The approved verification command changed; authorize a new objective.")
        })?;
    let argv: Vec<String> = serde_json::from_str(&check.argv_json)?;
    let program = argv
        .into_iter()
        .next()
        .ok_or_else(|| invalid("The approved verification command is empty."))?;
    conn.query_row(
        "SELECT receipt.id, receipt.snapshot_digest, source.source_digest, source.runner_digest
         FROM workflow_board_planned_checks planned
         JOIN workflow_board_check_receipts receipt ON receipt.id = planned.last_receipt_id
              AND receipt.card_id = planned.card_id AND receipt.check_id = planned.check_id
         JOIN workflow_board_cards card ON card.card_id = planned.card_id
         JOIN workflow_board_check_source_captures source ON source.receipt_id = receipt.id
         WHERE planned.card_id = ?1 AND planned.check_id = ?2
           AND planned.status = 'passed' AND receipt.status = 'passed' AND receipt.exit_code = 0
           AND receipt.invalidated_at IS NULL AND receipt.card_revision > ?3
           AND receipt.argv_json = planned.argv_json AND receipt.argv_json = ?4
           AND receipt.spec_digest = card.spec_digest AND receipt.plan_digest = card.plan_digest
           AND receipt.snapshot_digest = planned.product_snapshot_digest
           AND receipt.snapshot_digest = card.product_snapshot_digest
           AND source.capture_version = 1 AND source.runner_digest IS NOT NULL
           AND NOT EXISTS (
               SELECT 1 FROM workflow_objective_dispatches dispatch
               LEFT JOIN workflow_board_stage_runs stage
                  ON stage.card_id = dispatch.card_id AND stage.stable_launch_key = dispatch.stable_launch_key
               WHERE dispatch.objective_id = ?5
                 AND coalesce(julianday(receipt.executed_at) > julianday(stage.ended_at), 0) = 0
           )",
        params![gate.card_id, gate.check_id, gate.authorized_card_revision, check.argv_json, objective.objective_id],
        |row| Ok(VerificationEvidence {
            id: row.get(0)?, program, snapshot_digest: row.get(1)?,
            source_digest: row.get(2)?, runner_digest: row.get(3)?,
        }),
    ).optional()?.ok_or_else(|| invalid(format!(
        "Run planned check {} after the selected work settles, then resume this objective with its new current receipt.",
        gate.check_id
    )))
}

/// Validates the frozen scope before either automatic spawn or receipt settlement.
pub fn validate_automatic_dispatch(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
) -> Result<ExecutionObjective> {
    let objective = super::get_objective(conn, id)?;
    super::validate_scope(conn, &objective, environment, now)?;
    if objective.status
        != legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Running
        || super::outstanding(conn, &objective)?.is_some()
        || super::next_ready(conn, &objective)?.is_some()
    {
        return Err(invalid(
            "Automatic verification requires settled authorized Execute work.",
        ));
    }
    super::validate_project_dispatch_idle(conn, &objective.project_id, None)?;
    let gate = objective
        .verification
        .as_ref()
        .filter(|gate| gate.automatic == Some(true))
        .ok_or_else(|| invalid("Automatic verification was not explicitly authorized."))?;
    let planning = get_card_planning_detail(conn, &gate.card_id).map_err(repo)?;
    effective_execute_plan_approval(false, &planning.card_detail.approvals)
        .filter(|approval| approval.id == gate.approval_id)
        .ok_or_else(|| invalid("The automatic verification Plan approval changed."))?;
    if !planning.planned_checks.iter().any(|check| {
        check.check_id == gate.check_id
            && compute_prefixed_sha256(check.argv_json.as_bytes()) == gate.argv_digest
    }) {
        return Err(invalid("The automatic verification argv changed."));
    }
    Ok(objective)
}

pub fn claim_automatic_dispatch(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
    claim: legion_contracts::workflow_board::objective::ObjectiveCheckDispatchClaim,
) -> Result<()> {
    let tx = crate::workflow_board_repo::WriteTx::begin(conn)?;
    let mut objective = validate_automatic_dispatch(conn, id, environment, now)?;
    let gate = objective
        .verification
        .as_mut()
        .ok_or_else(|| invalid("Missing verification"))?;
    if gate.dispatch_claim.is_some() {
        return Err(invalid(
            "Automatic verification already claimed. Reconcile its exact receipt; automatic retry is disabled.",
        ));
    }
    gate.dispatch_claim = Some(claim);
    objective.revision += 1;
    super::save(conn, &objective)?;
    tx.commit()?;
    Ok(())
}
