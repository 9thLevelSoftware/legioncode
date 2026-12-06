#![forbid(unsafe_code)]
//! Scoped MCP stage committers for Execute tasks (`complete_task_from_stage_impl`)
//! and independent Review reports (`record_review_from_stage_impl`).

use std::sync::Arc;

use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowCardDetail,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::types_m3::{RecordReviewRunInput, ReviewFindingInput};
use legion_persistence::workflow_board_repo::{
    get_card_execution_detail, link_stage_run_thread, record_review_run,
};
use legion_workflows::definitions::WorkflowDefinitionsManager;
use legion_workflows::types::SignalAddress;
use serde_json::json;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_fs::{
    ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
};
use crate::workflow_board_hydration_m3::load_hydrated_card_detail;
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_stage_m3_preflight::get_stage_run_by_id;
use crate::workflow_board_task_settlement::settle_execute_attempt;
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

/// Tuple describing a raw review finding emitted from scoped MCP.
pub(crate) type RawReviewFindingTuple = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    String,
);

/// Parameters for [`complete_task_from_stage_impl`].
pub(crate) struct CompleteTaskFromStageParams<'a> {
    pub card_id_raw: &'a str,
    pub stage_run_id: &'a str,
    pub task_id: &'a str,
    pub outcome_status: &'a str,
    pub error_message: Option<&'a str>,
}

/// Parameters for [`record_review_from_stage_impl`].
pub(crate) struct RecordReviewFromStageParams<'a> {
    pub card_id_raw: &'a str,
    pub stage_run_id: &'a str,
    pub verdict: &'a str,
    pub summary: Option<&'a str>,
    pub findings: &'a [RawReviewFindingTuple],
}

/// Completes a bound Execute stage task via scoped MCP (with post-turn contract diff validation).
pub(crate) async fn complete_task_from_stage_impl(
    orchestrator: &Arc<Orchestrator>,
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    params: CompleteTaskFromStageParams<'_>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowCardDetail, WorkflowBoardRequestError> {
    let CompleteTaskFromStageParams {
        card_id_raw,
        stage_run_id,
        ..
    } = params;
    let card_id = validate_safe_card_id(card_id_raw)?;
    let _guard = acquire_card_lock(orchestrator, card_id).await;
    let (detail, wf_run_id, settled) = {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        let run = get_stage_run_by_id(&conn, stage_run_id)
            .map_err(|error| internal(error.to_string()))?
            .filter(|run| run.card_id == card_id)
            .ok_or_else(|| {
                WorkflowBoardRequestError::new(
                    WorkflowBoardRequestErrorCode::InvalidStageTransition,
                    "This Execute attempt does not belong to the card.",
                )
            })?;
        let settled = settle_execute_attempt(
            &conn,
            &run,
            params.task_id,
            params.outcome_status,
            params.error_message,
            &utc_now_iso(),
        )?;
        let detail = load_hydrated_card_detail(&conn, &settled.workspace_root, card_id)?;
        (detail, run.workflow_run_id, settled)
    };
    notify_project(&settled.project_id);
    signal_stage_wait(
        workflow_manager,
        wf_run_id,
        "await_execute_completion",
        json!({ "status": settled.outcome }),
        &format!("exec-{stage_run_id}"),
    )
    .await;
    Ok(detail)
}

async fn signal_stage_wait(
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    wf_run_id: Option<String>,
    wait_key: &str,
    payload: serde_json::Value,
    signal_key: &str,
) {
    if let Some(rid) = wf_run_id
        && let Some(mgr) = workflow_manager
    {
        let _ = mgr
            .engine()
            .signal(
                SignalAddress::Run {
                    run_id: rid,
                    wait: wait_key.to_owned(),
                },
                payload,
                signal_key,
                None,
            )
            .await;
    }
}

/// Records an independent review run via scoped MCP (strictly enforcing `disposition = "unresolved"`).
pub(crate) async fn record_review_from_stage_impl(
    orchestrator: &Arc<Orchestrator>,
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    params: RecordReviewFromStageParams<'_>,
    notify_project: impl Fn(&str),
) -> Result<(WorkflowCardDetail, String), WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(params.card_id_raw)?;
    let _guard = acquire_card_lock(orchestrator, card_id).await;
    let (detail, wf_run_id, project_id, settled_verdict) =
        persist_stage_review(orchestrator, card_id, &params, &utc_now_iso())?;
    notify_project(&project_id);
    signal_stage_wait(
        workflow_manager,
        wf_run_id,
        "await_review_completion",
        json!({ "verdict": settled_verdict }),
        &format!("rev-{}", params.stage_run_id),
    )
    .await;
    Ok((detail, settled_verdict))
}

fn persist_stage_review(
    orchestrator: &Orchestrator,
    card_id: &str,
    params: &RecordReviewFromStageParams<'_>,
    now_iso: &str,
) -> Result<(WorkflowCardDetail, Option<String>, String, String), WorkflowBoardRequestError> {
    let stage_run_id = params.stage_run_id;
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let exec = get_card_execution_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &exec.planning.card_detail.card;
    let sr = exec
        .planning
        .card_detail
        .stage_runs
        .iter()
        .find(|run| run.id == stage_run_id && run.stage == "review")
        .ok_or_else(|| internal("Review stage run missing"))?;
    if !matches!(
        sr.status.as_str(),
        "pending" | "launching" | "running" | "paused"
    ) || exec
        .review_runs
        .iter()
        .any(|review| review.stage_run_id.as_deref() == Some(stage_run_id))
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "This Review attempt is already settled or inactive.",
        ));
    }
    let ws_root = resolve_card_workspace_root(&conn, card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    let proof = crate::workflow_board_review_source::review_source_proof(
        &conn,
        stage_run_id,
        &ws_root,
        card.product_snapshot_digest.as_deref(),
        params.verdict,
        params.summary,
    )?;
    let review_id = format!("rvw-{}", Uuid::new_v4().simple());
    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let finding_refs: Vec<_> = params.findings.iter().map(review_finding_input).collect();
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| internal(err.to_string()))?;
    let updated = record_review_run(
        &conn,
        &RecordReviewRunInput {
            card_id,
            revision_id: &rev_id,
            review_id: &review_id,
            expected_revision: card.revision,
            stage_run_id: Some(stage_run_id),
            thread_id: sr.thread_id.as_deref(),
            snapshot_digest: proof.snapshot_digest.as_deref(),
            verdict: &proof.verdict,
            summary: proof.summary.as_deref(),
            findings: &finding_refs,
        },
        now_iso,
    )
    .map_err(map_repo_err)?;
    let sr_status = if proof.verdict == "failed" {
        "failed"
    } else {
        "completed"
    };
    link_stage_run_thread(
        &conn,
        &legion_persistence::workflow_board_repo::types::LinkStageRunThreadInput {
            id: &sr.id,
            status: sr_status,
            thread_id: sr.thread_id.as_deref(),
            workflow_run_id: sr.workflow_run_id.as_deref(),
            worktree_path: sr.worktree_path.as_deref(),
            branch: sr.branch.as_deref(),
            last_error: proof.failure_reason.as_deref(),
            ended_at: Some(now_iso),
        },
        now_iso,
    )
    .map_err(map_repo_err)?;
    tx.commit().map_err(|err| internal(err.to_string()))?;
    sync_card_json_file(&card_dir, &updated.planning.card_detail.card)?;
    let hydrated = load_hydrated_card_detail(&conn, &ws_root, card_id)?;
    Ok((
        hydrated,
        sr.workflow_run_id.clone(),
        card.project_id.clone(),
        proof.verdict,
    ))
}

fn review_finding_input(
    (id, severity, criterion, file, line, message): &RawReviewFindingTuple,
) -> ReviewFindingInput<'_> {
    ReviewFindingInput {
        id,
        severity,
        criterion_id: criterion.as_deref(),
        file_path: file.as_deref(),
        line: *line,
        message,
    }
}
