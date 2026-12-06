use legion_contracts::workflow_board::objective::{
    AuthorizeExecutionObjectiveInput, ExecutionObjective, ExecutionObjectiveStatus,
    ObjectiveReview, ObjectiveReviewClaim,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Result, invalid, repo};
use crate::workflow_board_repo::{
    WriteTx, effective_execute_plan_approval, get_card_planning_detail,
};

pub(super) fn bind(
    conn: &Connection,
    input: &AuthorizeExecutionObjectiveInput,
) -> Result<(Option<ObjectiveReview>, Vec<ObjectiveReview>)> {
    if input.review.is_some() && input.reviews.is_some() {
        return Err(invalid("Choose a single Review or an ordered Review list."));
    }
    let selected = input
        .reviews
        .clone()
        .unwrap_or_else(|| input.review.iter().cloned().collect());
    if input.reviews.is_some() && selected.is_empty() || selected.len() > 20 {
        return Err(invalid(
            "Authorize between 1 and 20 ordered Review targets.",
        ));
    }
    let mut bound = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for review in selected {
        if !seen.insert(review.card_id.clone()) {
            return Err(invalid("Review targets must be distinct selected cards."));
        }
        bound.push(bind_target(conn, input, &review.card_id)?);
    }
    let first = if bound.is_empty() {
        None
    } else {
        Some(bound.remove(0))
    };
    Ok((first, bound))
}

fn bind_target(
    conn: &Connection,
    input: &AuthorizeExecutionObjectiveInput,
    card: &str,
) -> Result<ObjectiveReview> {
    if !input.card_ids.iter().any(|id| id == card) {
        return Err(invalid("Review must belong to a selected card."));
    }
    let planning = get_card_planning_detail(conn, card).map_err(repo)?;
    let approval = effective_execute_plan_approval(false, &planning.card_detail.approvals)
        .ok_or_else(|| invalid("Review requires a current native Plan approval."))?;
    Ok(ObjectiveReview {
        card_id: card.to_owned(),
        approval_id: approval.id.clone(),
        authorized_card_revision: planning.card_detail.card.revision,
        dispatch_claim: None,
        review_id: None,
    })
}

pub fn validate_ready(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
) -> Result<ExecutionObjective> {
    let objective = super::get_objective(conn, id)?;
    super::validate_scope(conn, &objective, environment, now)?;
    if objective.status != ExecutionObjectiveStatus::Running
        || super::outstanding(conn, &objective)?.is_some()
        || super::next_ready(conn, &objective)?.is_some()
    {
        return Err(invalid(
            "Objective Review requires settled authorized Execute work.",
        ));
    }
    let gate = objective
        .review
        .as_ref()
        .filter(|gate| gate.review_id.is_none())
        .ok_or_else(|| invalid("No pending independent Review was authorized."))?;
    let planning = get_card_planning_detail(conn, &gate.card_id).map_err(repo)?;
    effective_execute_plan_approval(false, &planning.card_detail.approvals)
        .filter(|approval| approval.id == gate.approval_id)
        .ok_or_else(|| invalid("The objective Review Plan approval changed."))?;
    if objective
        .verification
        .as_ref()
        .is_some_and(|verification| verification.receipt_id.is_none())
    {
        return Err(invalid(
            "The selected verification check must pass before independent Review.",
        ));
    }
    Ok(objective)
}

pub fn claim_dispatch(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
    claim: ObjectiveReviewClaim,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    let mut objective = validate_ready(conn, id, environment, now)?;
    super::validate_project_dispatch_idle(conn, &objective.project_id, None)?;
    let count: u32 = conn.query_row(
        "SELECT count(*) FROM workflow_objective_dispatches WHERE objective_id=?1",
        [id],
        |row| row.get(0),
    )?;
    let prior_reviews = u32::try_from(objective.completed_reviews.len())
        .map_err(|_| invalid("Review count exceeds its bounded scope."))?;
    if count.saturating_add(prior_reviews) >= objective.max_dispatches {
        return Err(invalid(
            "Dispatch limit reached before Review; inspect completed scope and authorize remaining work.",
        ));
    }
    let key = stable_launch_key(&objective);
    let gate = objective
        .review
        .as_mut()
        .ok_or_else(|| invalid("Review is missing."))?;
    if gate.dispatch_claim.is_some() {
        return Err(invalid(
            "Objective Review is already claimed. Reconcile its exact attempt; automatic retry is disabled.",
        ));
    }
    if claim.stable_launch_key != key {
        return Err(invalid(
            "Objective Review claim key does not match its authority.",
        ));
    }
    gate.dispatch_claim = Some(claim);
    objective.revision += 1;
    super::save(conn, &objective)?;
    tx.commit()?;
    Ok(())
}

pub fn stable_launch_key(objective: &ExecutionObjective) -> String {
    if objective.completed_reviews.is_empty() {
        format!("objective:{}:review", objective.objective_id)
    } else {
        format!(
            "objective-review-v2:{}:{}:{}:review",
            objective.objective_id.len(),
            objective.objective_id,
            objective.completed_reviews.len() + 1
        )
    }
}

pub struct ReviewAttempt {
    pub status: String,
    pub thread_id: Option<String>,
    pub review_id: Option<String>,
    pub verdict: Option<String>,
    pub source_digest: String,
    pub snapshot_digest: String,
}

pub fn exact_attempt(conn: &Connection, gate: &ObjectiveReview) -> Result<Option<ReviewAttempt>> {
    let claim = gate
        .dispatch_claim
        .as_ref()
        .ok_or_else(|| invalid("Review claim is missing."))?;
    Ok(conn.query_row(
        "SELECT stage.status, stage.thread_id, review.id, review.verdict,
                capture.source_digest, capture.snapshot_digest
         FROM workflow_board_stage_runs stage
         JOIN workflow_board_review_source_captures capture ON capture.stage_run_id=stage.id AND capture.capture_version=1
         LEFT JOIN workflow_board_review_runs review ON review.stage_run_id=stage.id
              AND review.card_id=stage.card_id AND review.status='completed'
              AND review.thread_id=stage.thread_id
              AND review.source_capture_required=1 AND review.snapshot_digest=capture.snapshot_digest
         WHERE stage.card_id=?1 AND stage.stage='review' AND stage.stable_launch_key=?2
           AND stage.card_revision >= ?3
         ORDER BY stage.attempt DESC LIMIT 1",
        params![gate.card_id, claim.stable_launch_key, gate.authorized_card_revision],
        |row| Ok(ReviewAttempt {status:row.get(0)?,thread_id:row.get(1)?,review_id:row.get(2)?,verdict:row.get(3)?,source_digest:row.get(4)?,snapshot_digest:row.get(5)?}),
    ).optional()?)
}

pub fn complete(
    conn: &Connection,
    id: &str,
    environment: &str,
    now: i64,
    review_id: &str,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    let mut objective = validate_ready(conn, id, environment, now)?;
    let gate = objective
        .review
        .as_mut()
        .ok_or_else(|| invalid("Review is missing."))?;
    let attempt =
        exact_attempt(conn, gate)?.ok_or_else(|| invalid("Review attempt is missing."))?;
    if attempt.status != "completed"
        || attempt.verdict.as_deref() != Some("pass")
        || attempt.review_id.as_deref() != Some(review_id)
    {
        return Err(invalid(
            "Only the exact passing independent Review can finish this objective.",
        ));
    }
    gate.review_id = Some(review_id.into());
    if objective.pending_reviews.is_empty() {
        if objective.wait_for_change_acceptance != Some(true) {
            objective.status = ExecutionObjectiveStatus::ExecutionComplete;
        }
    } else {
        let completed = objective
            .review
            .replace(objective.pending_reviews.remove(0))
            .ok_or_else(|| invalid("Completed Review target is missing."))?;
        objective.completed_reviews.push(completed);
    }
    objective.revision += 1;
    super::save(conn, &objective)?;
    tx.commit()?;
    Ok(())
}
