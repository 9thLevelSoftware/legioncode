use std::sync::Arc;

use legion_contracts::permissions::EnvironmentScope;
use legion_contracts::workflow_board::objective::{ExecutionObjective, ObjectiveVerification};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    auth_records::active_human_session_grants,
    execution_objective_repo::verification::current_evidence,
    product_target_repo::ProductTargetError,
    workflow_board_repo::{
        get_card_detail, product_governance::validate_current_plan_product_governance,
    },
};
use rusqlite::Connection;

use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_execute_admission::{
    checkout_has_active_writer_excluding_key, checkout_identity,
};
use crate::workflow_board_fs::resolve_card_workspace_root;
use crate::workflow_board_locks::try_acquire_checkout_dispatch;
use crate::workflow_board_snapshot::{
    capture_check_source_inputs, compute_product_snapshot_digest,
};

use super::{checkout_binding, now_ms};

pub(super) fn verify(
    orchestrator: &Arc<Orchestrator>,
    conn: &Connection,
    objective: &ExecutionObjective,
    gate: &ObjectiveVerification,
) -> Result<String, ProductTargetError> {
    verify_with_checkout(orchestrator, conn, objective, gate, None, None)
}

pub(super) fn verify_for_review(
    orchestrator: &Arc<Orchestrator>,
    conn: &Connection,
    objective: &ExecutionObjective,
    gate: &ObjectiveVerification,
    held_checkout: &str,
    review_key: Option<&str>,
) -> Result<String, ProductTargetError> {
    verify_with_checkout(
        orchestrator,
        conn,
        objective,
        gate,
        Some(held_checkout),
        review_key,
    )
}

fn verify_with_checkout(
    orchestrator: &Arc<Orchestrator>,
    conn: &Connection,
    objective: &ExecutionObjective,
    gate: &ObjectiveVerification,
    held_checkout: Option<&str>,
    review_key: Option<&str>,
) -> Result<String, ProductTargetError> {
    let invalid = |message: &str| ProductTargetError::InvalidInput(message.to_owned());
    let evidence = current_evidence(conn, objective, gate).map_err(|error| {
        if gate.dispatch_claim.is_some() {
            invalid("Automatic verification was interrupted or has no current passing exact receipt. Inspect its effects and authorize a new objective; automatic retry is disabled.")
        } else { error }
    })?;
    if let Some(claim) = &gate.dispatch_claim
        && (evidence.id != claim.receipt_id
            || evidence.snapshot_digest != claim.snapshot_digest
            || evidence.source_digest != claim.source_digest
            || evidence.runner_digest != claim.runner_digest)
    {
        return Err(invalid(
            "Automatic verification requires its exact claimed receipt; automatic retry is disabled.",
        ));
    }
    validate_current_plan_product_governance(conn, &gate.card_id)?;
    let actual = checkout_binding(conn, &gate.card_id)?;
    if objective.checkout_bindings.get(&gate.card_id) != Some(&actual) {
        return Err(invalid(
            "The verification checkout or branch changed; authorize a new objective.",
        ));
    }
    let card = get_card_detail(conn, &gate.card_id)?.card;
    let workspace =
        resolve_card_workspace_root(conn, &card).map_err(|error| invalid(&error.message))?;
    let checkout = workspace
        .to_str()
        .and_then(checkout_identity)
        .ok_or_else(|| invalid("The verification checkout is unavailable."))?;
    let _permit = if held_checkout == Some(checkout.as_str()) {
        None
    } else {
        Some(
            try_acquire_checkout_dispatch(orchestrator, &checkout).map_err(|()| {
                invalid("Checkout dispatch is in progress; resume after it settles.")
            })?,
        )
    };
    if checkout_has_active_writer_excluding_key(conn, &checkout, review_key)
        .map_err(|error| invalid(&error.message))?
    {
        return Err(invalid(
            "A checkout writer is still queued or active; resume after it settles.",
        ));
    }
    let source =
        capture_check_source_inputs(&workspace).map_err(|error| invalid(&error.message))?;
    if evidence.snapshot_digest != compute_product_snapshot_digest(&workspace)
        || evidence.source_digest != source
    {
        return Err(invalid(
            "Verification source changed. Run the selected planned check again, then resume.",
        ));
    }
    let runner = CheckLaunchIdentity::capture(&workspace, &evidence.program)
        .map_err(|error| invalid(&error.message))?;
    if runner.digest != evidence.runner_digest {
        return Err(invalid(
            "Verification runner changed. Run the selected planned check again, then resume.",
        ));
    }
    if !crate::workflow_board_immutable_route::is_current(
        conn,
        &gate.card_id,
        &gate.check_id,
        &workspace,
    )
    .map_err(|error| invalid(&error.message))?
    {
        return Err(invalid(
            "Immutable verification input or sandbox changed. Run the selected Check again, then resume.",
        ));
    }
    if !active_human_session_grants(
        conn,
        &objective.actor,
        &objective.session_id,
        EnvironmentScope::OrchestrationOperate,
        now_ms(),
    )
    .map_err(|error| invalid(&error.to_string()))?
    {
        return Err(invalid(
            "The objective authorizer's session expired or was revoked; sign in and resume.",
        ));
    }
    Ok(evidence.id)
}
