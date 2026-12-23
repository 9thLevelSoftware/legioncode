use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::objective::{
    ExecutionObjective, ExecutionObjectiveStatus, ObjectiveReviewClaim,
};
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardStageRunStage, WorkflowBoardStartStageInput,
};
use legion_persistence::execution_objective_repo::{self as repo, review};
use legion_persistence::workflow_board_repo::{
    get_card_detail, product_governance::validate_current_plan_product_governance,
};
use rusqlite::{Connection, OptionalExtension};

use super::{ProjectWorkflowBoardService, checkout_binding, now_ms};
use crate::workflow_board_execute_admission::{
    checkout_has_active_writer_excluding_key, checkout_identity,
};
use crate::workflow_board_fs::resolve_card_workspace_root;
use crate::workflow_board_locks::{
    acquire_card_lock, acquire_checkout_dispatch, acquire_project_dispatch,
};
use crate::workflow_board_snapshot::{
    capture_check_source_inputs, compute_product_snapshot_digest,
};
use crate::workflow_board_stage_prep::StageLaunchEnv;
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

impl ProjectWorkflowBoardService {
    pub(super) async fn dispatch_objective_review(&self, id: &str) {
        let _worker = self.objective_worker.lock().await;
        if let Err(error) = self.run_objective_review(id).await
            && let Ok(conn) = self.orchestrator.sink().db().lock()
            && let Ok(objective) = repo::get_objective(&conn, id)
            && objective.status == ExecutionObjectiveStatus::Running
        {
            let _ = repo::block_objective(&conn, id, &error.message);
            self.notify_project(&objective.project_id);
        }
    }

    async fn run_objective_review(&self, id: &str) -> Result<(), WorkflowBoardRequestError> {
        let objective = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            let objective = repo::get_objective(&conn, id).map_err(repo_error)?;
            if objective.status != ExecutionObjectiveStatus::Running || objective.review.is_none() {
                return Ok(());
            }
            if review::validate_ready(&conn, id, self.environment_id.as_str(), now_ms()).is_err() {
                return Ok(());
            }
            objective
        };
        let gate = objective
            .review
            .as_ref()
            .ok_or_else(|| internal("Missing Review gate"))?;
        let card = acquire_card_lock(&self.orchestrator, &gate.card_id).await;
        let project = acquire_project_dispatch(&self.orchestrator, &objective.project_id).await;
        let root = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            let detail = get_card_detail(&conn, &gate.card_id).map_err(map_repo_err)?;
            resolve_card_workspace_root(&conn, &detail.card)?
        };
        let checkout = root
            .to_str()
            .and_then(checkout_identity)
            .ok_or_else(|| internal("Objective Review checkout is unavailable"))?;
        let checkout_guard = acquire_checkout_dispatch(&self.orchestrator, &checkout).await;
        let launch = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            let current = review::validate_ready(&conn, id, self.environment_id.as_str(), now_ms())
                .map_err(repo_error)?;
            if current != objective {
                return Ok(());
            }
            validate_checkout(&conn, &current, &checkout)?;
            validate_completed_reviews(&conn, &current)?;
            verify_selected_check(&self.orchestrator, &conn, &current, &checkout)?;
            if gate.dispatch_claim.is_some() {
                reconcile_review(&conn, &current, &root, self.environment_id.as_str())?;
                if repo::get_objective(&conn, id).map_err(repo_error)?.revision != current.revision
                {
                    self.notify_project(&current.project_id);
                }
                return Ok(());
            }
            let claim = ObjectiveReviewClaim {
                stable_launch_key: review::stable_launch_key(&current),
                source_digest: capture_check_source_inputs(&root)?,
                snapshot_digest: compute_product_snapshot_digest(&root),
            };
            review::claim_dispatch(
                &conn,
                id,
                self.environment_id.as_str(),
                now_ms(),
                claim.clone(),
            )
            .map_err(repo_error)?;
            let detail = get_card_detail(&conn, &gate.card_id).map_err(map_repo_err)?;
            WorkflowBoardStartStageInput {
                card_id: WorkflowCardId::new(&gate.card_id)
                    .map_err(|error| internal(error.to_string()))?,
                expected_revision: u64::try_from(detail.card.revision)
                    .map_err(|error| internal(error.to_string()))?,
                stage: WorkflowBoardStageRunStage::Review,
                task_id: None,
                stable_launch_key: Some(claim.stable_launch_key),
                model_selection: None,
                runtime_mode: None,
                interaction_mode: None,
                workspace_strategy: None,
                acknowledge_unsupported_policies: None,
                acknowledged_policies: None,
            }
        };
        drop(checkout_guard);
        drop(project);
        drop(card);
        self.notify_project(&objective.project_id);
        self.start_stage_internal(&launch, None).await?;
        Ok(())
    }
}

fn validate_checkout(
    conn: &Connection,
    objective: &ExecutionObjective,
    checkout: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let gate = objective
        .review
        .as_ref()
        .ok_or_else(|| internal("Missing Review gate"))?;
    if objective.checkout_bindings.get(&gate.card_id)
        != Some(&checkout_binding(conn, &gate.card_id).map_err(repo_error)?)
    {
        return Err(internal(
            "Objective Review checkout or branch changed; authorize a new objective.",
        ));
    }
    let card = get_card_detail(conn, &gate.card_id)
        .map_err(map_repo_err)?
        .card;
    let root = resolve_card_workspace_root(conn, &card)?;
    if root.to_str().and_then(checkout_identity).as_deref() != Some(checkout) {
        return Err(internal("Objective Review checkout changed."));
    }
    validate_current_plan_product_governance(conn, &gate.card_id).map_err(map_repo_err)?;
    if checkout_has_active_writer_excluding_key(
        conn,
        checkout,
        gate.dispatch_claim
            .as_ref()
            .map(|claim| claim.stable_launch_key.as_str()),
    )? {
        return Err(internal(
            "A checkout writer is queued or active; inspect before Review.",
        ));
    }
    Ok(())
}

fn reconcile_review(
    conn: &Connection,
    objective: &ExecutionObjective,
    root: &std::path::Path,
    environment: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let gate = objective
        .review
        .as_ref()
        .ok_or_else(|| internal("Missing Review gate"))?;
    let claim = gate
        .dispatch_claim
        .as_ref()
        .ok_or_else(|| internal("Missing Review claim"))?;
    let attempt = review::exact_attempt(conn, gate).map_err(repo_error)?
        .ok_or_else(|| internal("Objective Review was interrupted without an exact attempt. Reconcile its effects; automatic retry is disabled."))?;
    if attempt.source_digest != claim.source_digest
        || attempt.snapshot_digest != claim.snapshot_digest
        || capture_check_source_inputs(root)? != claim.source_digest
        || compute_product_snapshot_digest(root) != claim.snapshot_digest
    {
        return Err(internal(
            "Objective Review source changed. Inspect its findings and authorize a new objective.",
        ));
    }
    if attempt.status == "running" && attempt.thread_id.is_some() {
        return Ok(());
    }
    if attempt.status != "completed" || attempt.verdict.as_deref() != Some("pass") {
        return Err(internal(
            "Objective Review has findings, failed, or has an uncertain launch. Inspect its exact attempt; automatic retry is disabled.",
        ));
    }
    let active: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_runs WHERE thread_id=?1 AND status IN ('queued','preparing','starting','running','waiting'))
          OR EXISTS(SELECT 1 FROM orchestration_v2_effect_outbox WHERE thread_id=?1 AND effect_type IN ('provider-turn.start','provider-turn.restart') AND status IN ('pending','running'))",
        [attempt.thread_id.as_deref()], |row| row.get(0),
    ).map_err(|error| internal(error.to_string()))?;
    if active {
        return Ok(());
    }
    let review_id = attempt
        .review_id
        .ok_or_else(|| internal("Exact Review receipt is missing; automatic retry is disabled."))?;
    review::complete(
        conn,
        &objective.objective_id,
        environment,
        now_ms(),
        &review_id,
    )
    .map_err(repo_error)
}

pub(super) fn validate_completed_reviews(
    conn: &Connection,
    objective: &ExecutionObjective,
) -> Result<(), WorkflowBoardRequestError> {
    for gate in objective.completed_reviews.iter().chain(
        objective
            .review
            .iter()
            .filter(|gate| gate.review_id.is_some()),
    ) {
        let card = get_card_detail(conn, &gate.card_id)
            .map_err(map_repo_err)?
            .card;
        let root = resolve_card_workspace_root(conn, &card)?;
        let claim = gate
            .dispatch_claim
            .as_ref()
            .ok_or_else(|| internal("Completed Review claim is missing."))?;
        let attempt = review::exact_attempt(conn, gate)
            .map_err(repo_error)?
            .ok_or_else(|| internal("Completed Review attempt is missing."))?;
        if attempt.status != "completed"
            || attempt.verdict.as_deref() != Some("pass")
            || attempt.review_id != gate.review_id
            || attempt.source_digest != claim.source_digest
            || attempt.snapshot_digest != claim.snapshot_digest
            || capture_check_source_inputs(&root)? != claim.source_digest
            || compute_product_snapshot_digest(&root) != claim.snapshot_digest
        {
            return Err(internal(
                "A prior objective Review changed or lost its exact passing receipt. Inspect before continuing.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn verify_launch(
    env: &StageLaunchEnv<'_>,
    card: &str,
    key: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    let id: Option<String> = conn.query_row(
        "SELECT objective_id FROM workflow_execution_objectives WHERE json_extract(snapshot_json,'$.review.dispatchClaim.stableLaunchKey')=?1",
        [key], |row| row.get(0),
    ).optional().map_err(|error| internal(error.to_string()))?;
    let id = id.ok_or_else(|| internal("Objective Review claim is missing."))?;
    let objective =
        review::validate_ready(&conn, &id, env.environment_id, now_ms()).map_err(repo_error)?;
    let gate = objective
        .review
        .as_ref()
        .filter(|gate| gate.card_id == card)
        .ok_or_else(|| internal("Objective Review card is outside its scope."))?;
    let root = resolve_card_workspace_root(
        &conn,
        &get_card_detail(&conn, card).map_err(map_repo_err)?.card,
    )?;
    let checkout = root
        .to_str()
        .and_then(checkout_identity)
        .ok_or_else(|| internal("Objective Review checkout is unavailable."))?;
    validate_checkout(&conn, &objective, &checkout)?;
    validate_completed_reviews(&conn, &objective)?;
    verify_selected_check(env.orchestrator, &conn, &objective, &checkout)?;
    let claim = gate
        .dispatch_claim
        .as_ref()
        .ok_or_else(|| internal("Objective Review claim is missing."))?;
    if claim.source_digest != capture_check_source_inputs(&root)?
        || claim.snapshot_digest != compute_product_snapshot_digest(&root)
    {
        return Err(internal("Objective Review source changed before launch."));
    }
    Ok(())
}

fn repo_error(error: impl std::fmt::Display) -> WorkflowBoardRequestError {
    internal(error.to_string())
}

fn verify_selected_check(
    orchestrator: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    conn: &Connection,
    objective: &ExecutionObjective,
    checkout: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(check) = &objective.verification else {
        return Ok(());
    };
    let key = objective
        .review
        .as_ref()
        .and_then(|review| review.dispatch_claim.as_ref())
        .map(|claim| claim.stable_launch_key.as_str());
    let receipt =
        super::verification::verify_for_review(orchestrator, conn, objective, check, checkout, key)
            .map_err(repo_error)?;
    if check.receipt_id.as_deref() != Some(receipt.as_str()) {
        return Err(internal(
            "The objective's exact verification receipt changed before Review completion.",
        ));
    }
    Ok(())
}
