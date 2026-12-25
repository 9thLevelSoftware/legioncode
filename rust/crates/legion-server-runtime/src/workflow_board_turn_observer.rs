#![forbid(unsafe_code)]
//! Background & catch-up observer for settled board stage turns.

use std::sync::Arc;

use legion_contracts::orchestration::DomainEventPayload;
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::types_m3::{RecordReviewRunInput, ReviewFindingInput};
use legion_persistence::workflow_board_repo::{
    get_card_execution_detail, get_latest_stage_run_for_thread, link_stage_run_thread,
    record_review_run,
};
use legion_workflows::definitions::WorkflowDefinitionsManager;
use legion_workflows::traits::AgentEnding;
use legion_workflows::types::SignalAddress;
use serde_json::json;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board::ProjectWorkflowBoardService;
use crate::workflow_board_chat_failure::settle_failed_draft;
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_execute_outcome::parse_execute_outcome;
use crate::workflow_board_fs::{ensure_confined_card_dir, resolve_card_workspace_root};
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_review_parse::parse_review_settlement;
use crate::workflow_board_stage_m3_preflight::get_stage_run_by_id;
use crate::workflow_board_task_settlement::settle_execute_attempt;
use crate::workflow_driver_pump::read_turn_settlement;

#[path = "workflow_board_result_recovery.rs"]
pub(crate) mod result_recovery;

/// Spawns the event-driven observer watching orchestrator turn settlements for board stage runs.
pub(crate) fn spawn_board_turn_observer(
    board: ProjectWorkflowBoardService,
) -> tokio::task::JoinHandle<()> {
    let mut sub = board.orchestrator_ref().subscribe();
    let mut changes = board.subscribe_changes();
    tokio::spawn(async move {
        process_settled_board_turns(&board).await;
        board.process_execution_objectives().await;
        loop {
            tokio::select! {
                event = sub.recv() => {
                    let Some(persisted) = event else {break;};
                    if let DomainEventPayload::RunUpdated { .. } = persisted.event.payload {
                        maybe_settle_thread_turn(&board, persisted.event.thread_id.as_str()).await;
                        board.process_execution_objectives().await;
                    }
                },
                notification = changes.recv() => {
                    match notification {
                        Ok(project)=>board.process_project_execution_objectives(&project).await,
                        Err(tokio::sync::broadcast::error::RecvError::Closed)=>break,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>board.process_execution_objectives().await,
                    }
                },
            }
        }
    })
}

/// Settles every `'running'` Execute/Review stage run whose turn has completed, and every
/// chat-drafted Spec/Plan stage run whose turn has failed.
pub(crate) async fn process_settled_board_turns(board: &ProjectWorkflowBoardService) {
    let candidates: Vec<(String, String)> = {
        let Ok(conn) = board.orchestrator_ref().sink().db().lock() else {
            return;
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT thread_id, stage
             FROM workflow_board_stage_runs
             WHERE status = 'running'
               AND (stage IN ('execute', 'review')
                    OR (stage IN ('spec', 'plan') AND EXISTS (
                      SELECT 1 FROM workflow_board_chat_links link
                      WHERE link.card_id = workflow_board_stage_runs.card_id
                        AND link.thread_id = workflow_board_stage_runs.thread_id
                        AND link.unlinked_at IS NULL)))
               AND thread_id IS NOT NULL",
        ) else {
            return;
        };
        let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        else {
            return;
        };
        rows.filter_map(Result::ok).collect()
    };
    for (thread_id, _) in candidates {
        maybe_settle_thread_turn(board, &thread_id).await;
    }
    result_recovery::recover_execute_waits(board).await;
}

async fn maybe_settle_thread_turn(board: &ProjectWorkflowBoardService, thread_id: &str) {
    if let Some(project) = settle_failed_draft(board.orchestrator_ref(), thread_id).await {
        board.notify_project_change(&project);
    }
    settle_thread_if_ready(
        board.orchestrator_ref(),
        board.workflow_manager_ref(),
        thread_id,
        &|pid| board.notify_project_change(pid),
    )
    .await;
}

/// Settles an active Execute/Review stage run bound to `thread_id` if its turn has already ended.
pub(crate) async fn settle_thread_if_ready(
    orchestrator: &Arc<Orchestrator>,
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    thread_id: &str,
    notify_project: &impl Fn(&str),
) {
    let stage_run = {
        let Ok(conn) = orchestrator.sink().db().lock() else {
            return;
        };
        get_latest_stage_run_for_thread(&conn, thread_id)
            .ok()
            .flatten()
    };
    let Some(sr) = stage_run else {
        return;
    };
    if sr.status != "running" || !matches!(sr.stage.as_str(), "execute" | "review") {
        return;
    }
    let Ok(Some(settlement)) = read_turn_settlement(orchestrator, thread_id, "") else {
        return;
    };

    let _guard = acquire_card_lock(orchestrator, &sr.card_id).await;
    if sr.stage == "execute" {
        settle_execute_turn(
            orchestrator,
            workflow_manager,
            &sr.id,
            &settlement,
            notify_project,
        )
        .await;
    } else {
        settle_review_turn(
            orchestrator,
            workflow_manager,
            &sr.id,
            &settlement,
            notify_project,
        )
        .await;
    }
}

async fn settle_execute_turn(
    orchestrator: &Arc<Orchestrator>,
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    stage_run_id: &str,
    settlement: &legion_workflows::traits::AgentResult,
    notify_project: &impl Fn(&str),
) {
    let signal_info = persist_execute_settlement(orchestrator, stage_run_id, settlement);
    if let Some((pid, wf_run_id, outcome)) = signal_info {
        notify_project(&pid);
        if let Some(rid) = wf_run_id
            && let Some(mgr) = workflow_manager
        {
            let _ = mgr
                .engine()
                .signal(
                    SignalAddress::Run {
                        run_id: rid.clone(),
                        wait: "await_execute_completion".to_owned(),
                    },
                    json!({ "status": outcome }),
                    &format!("exec-{stage_run_id}"),
                    None,
                )
                .await;
        }
    }
}

fn persist_execute_settlement(
    orchestrator: &Arc<Orchestrator>,
    stage_run_id: &str,
    settlement: &legion_workflows::traits::AgentResult,
) -> Option<(String, Option<String>, String)> {
    let conn = orchestrator.sink().db().lock().ok()?;
    let sr = get_stage_run_by_id(&conn, stage_run_id).ok().flatten()?;
    let task_id = sr.task_id.as_deref()?;
    let outcome = parse_execute_outcome(settlement, task_id);
    let settled = settle_execute_attempt(
        &conn,
        &sr,
        task_id,
        outcome.status,
        outcome.report.as_deref(),
        &utc_now_iso(),
    )
    .ok()?;
    Some((settled.project_id, sr.workflow_run_id, settled.outcome))
}

async fn settle_review_turn(
    orchestrator: &Arc<Orchestrator>,
    workflow_manager: Option<&Arc<WorkflowDefinitionsManager>>,
    stage_run_id: &str,
    settlement: &legion_workflows::traits::AgentResult,
    notify_project: &impl Fn(&str),
) {
    let signal_info = persist_review_settlement(orchestrator, stage_run_id, settlement);
    if let Some((pid, wf_run_id, verdict)) = signal_info {
        notify_project(&pid);
        if let Some(rid) = wf_run_id
            && let Some(mgr) = workflow_manager
        {
            let _ = mgr
                .engine()
                .signal(
                    SignalAddress::Run {
                        run_id: rid.clone(),
                        wait: "await_review_completion".to_owned(),
                    },
                    json!({ "verdict": verdict }),
                    &format!("rev-{stage_run_id}"),
                    None,
                )
                .await;
        }
    }
}

fn persist_review_settlement(
    orchestrator: &Arc<Orchestrator>,
    stage_run_id: &str,
    settlement: &legion_workflows::traits::AgentResult,
) -> Option<(String, Option<String>, String)> {
    let conn = orchestrator.sink().db().lock().ok()?;
    let sr = get_stage_run_by_id(&conn, stage_run_id).ok().flatten()?;
    if sr.status != "running" {
        return None;
    }
    let exec = get_card_execution_detail(&conn, &sr.card_id).ok()?;
    let card = &exec.planning.card_detail.card;
    let ws_root = resolve_card_workspace_root(&conn, card).ok()?;
    let card_dir = ensure_confined_card_dir(&ws_root, &sr.card_id).ok()?;
    let now = utc_now_iso();
    let already_recorded = exec
        .review_runs
        .iter()
        .any(|r| r.stage_run_id.as_deref() == Some(&sr.id) && r.status != "historical");

    let mut verdict_str = "failed".to_owned();
    let mut failure_reason: Option<String> = None;
    if !already_recorded {
        let parsed = parse_review_settlement(settlement);
        let proof = crate::workflow_board_review_source::review_source_proof(
            &conn,
            &sr.id,
            &ws_root,
            card.product_snapshot_digest.as_deref(),
            &parsed.verdict,
            parsed.summary.as_deref(),
        )
        .ok()?;

        verdict_str.clone_from(&proof.verdict);
        if proof.verdict == "failed" {
            failure_reason.clone_from(&proof.summary);
        }
        let review_id = format!("rvw-{}", Uuid::new_v4().simple());
        let rev_id = format!("rev-{}", Uuid::new_v4().simple());
        let finding_refs: Vec<_> = parsed.findings.iter().map(review_finding_input).collect();
        match record_review_run(
            &conn,
            &RecordReviewRunInput {
                card_id: &sr.card_id,
                revision_id: &rev_id,
                review_id: &review_id,
                expected_revision: card.revision,
                stage_run_id: Some(&sr.id),
                thread_id: sr.thread_id.as_deref(),
                snapshot_digest: proof.snapshot_digest.as_deref(),
                verdict: &proof.verdict,
                summary: proof.summary.as_deref(),
                findings: &finding_refs,
            },
            &now,
        ) {
            Ok(updated) => {
                let _ = sync_card_json_file(&card_dir, &updated.planning.card_detail.card);
            }
            Err(err) => {
                "failed".clone_into(&mut verdict_str);
                failure_reason = Some(err.to_string());
            }
        }
    } else if let Some(existing_rev) = exec
        .review_runs
        .iter()
        .find(|r| r.stage_run_id.as_deref() == Some(&sr.id))
    {
        verdict_str.clone_from(&existing_rev.verdict);
    }

    let sr_status = if settlement.ending == AgentEnding::Completed
        && verdict_str != "failed"
        && failure_reason.is_none()
    {
        "completed"
    } else {
        "failed"
    };
    let last_err = if sr_status == "failed" {
        failure_reason.or_else(|| Some(settlement.detail.clone()))
    } else {
        None
    };
    let _ = link_stage_run_thread(
        &conn,
        &legion_persistence::workflow_board_repo::types::LinkStageRunThreadInput {
            id: &sr.id,
            status: sr_status,
            thread_id: sr.thread_id.as_deref(),
            workflow_run_id: sr.workflow_run_id.as_deref(),
            worktree_path: sr.worktree_path.as_deref(),
            branch: sr.branch.as_deref(),
            last_error: last_err.as_deref(),
            ended_at: Some(&now),
        },
        &now,
    );
    Some((card.project_id.clone(), sr.workflow_run_id, verdict_str))
}

fn review_finding_input(
    finding: &crate::workflow_board_review_parse::ParsedReviewFinding,
) -> ReviewFindingInput<'_> {
    ReviewFindingInput {
        id: &finding.id,
        severity: &finding.severity,
        criterion_id: finding.criterion_id.as_deref(),
        file_path: finding.file.as_deref(),
        line: finding.line,
        message: &finding.message,
    }
}
