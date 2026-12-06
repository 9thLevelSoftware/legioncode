#![forbid(unsafe_code)]
//! Execute (`workflowBoard.execute@1`) and fresh-thread Review (`workflowBoard.review@1`)
//! stage launching with baseline capture, worktree backfill, and task claim.

use std::path::Path;

use legion_contracts::ids::{RunId, ThreadId, WorkflowBoardStageRunId, WorkflowCardId};
use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardStageRunStage,
    WorkflowBoardStartStageInput, WorkflowBoardStartStageResult,
};
use legion_persistence::workflow_board_repo::types_m3::ClaimOrStartTaskInput;
use legion_persistence::workflow_board_repo::{
    claim_or_start_task, get_card_detail, get_card_execution_detail, link_stage_run_thread,
    set_card_worktree_if_unset,
};
use serde_json::json;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_briefs::stage_brief_and_upsert_run;
use crate::workflow_board_briefs_m3::{
    build_execute_stage_payload, prepare_execute_brief_inputs, prepare_review_brief_inputs,
    sync_materialized_worktree_baseline_and_brief,
};
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_diff::{capture_worktree_baseline, save_task_baseline};
use crate::workflow_board_fs::{
    ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
};
use crate::workflow_board_locks::{acquire_card_lock, acquire_project_dispatch};
use crate::workflow_board_stage::launch_fresh_workflow_run;
use crate::workflow_board_stage_exec::{finalize_fresh_stage_run, resume_existing_stage_run};
use crate::workflow_board_stage_m3_preflight::{
    M3LaunchContext, copy_card_dir_if_new_worktree, load_and_validate_m3_launch,
};
use crate::workflow_board_stage_prep::{StageLaunchEnv, internal_err, query_thread_workspace};
use crate::workflow_board_turn_observer::settle_thread_if_ready;
use crate::workflow_board_types::{db_lock_err, map_repo_err};

pub(crate) async fn start_m3_stage_impl(
    env: &StageLaunchEnv<'_>,
    input: &WorkflowBoardStartStageInput,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardStartStageResult, WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let mut res = {
        let _card_guard = acquire_card_lock(env.orchestrator, card_id).await;
        let objective_review = input.stage == WorkflowBoardStageRunStage::Review
            && input.stable_launch_key.as_deref().is_some_and(|key| {
                legion_contracts::workflow_board::objective::is_objective_launch_key(key)
            });
        let _dispatch_guard =
            if input.stage == WorkflowBoardStageRunStage::Execute || objective_review {
                let project_id = {
                    let conn = env
                        .orchestrator
                        .sink()
                        .db()
                        .lock()
                        .map_err(|_| db_lock_err())?;
                    get_card_detail(&conn, card_id)
                        .map_err(map_repo_err)?
                        .card
                        .project_id
                };
                Some(acquire_project_dispatch(env.orchestrator, &project_id).await)
            } else {
                None
            };
        if input.stage == WorkflowBoardStageRunStage::Execute {
            crate::workflow_board::verify_objective_launch(
                env,
                card_id,
                input.task_id.as_deref().unwrap_or(""),
                input.stable_launch_key.as_deref().unwrap_or(""),
            )?;
        }
        if objective_review {
            crate::workflow_board::verify_objective_review_launch(
                env,
                card_id,
                input.stable_launch_key.as_deref().unwrap_or(""),
            )?;
        }
        let ctx = load_and_validate_m3_launch(env, card_id, input, &notify_project)?;
        let _checkout_guard =
            if ctx.stage == WorkflowBoardStageRunStage::Execute || objective_review {
                crate::workflow_board_execute_admission::acquire_execute_checkout(env, &ctx).await?
            } else {
                None
            };

        if let Some(ref sr) = ctx.reusable {
            return resume_m3_stage(env, &ctx, sr).await;
        }

        let mgr = env.workflow_manager.ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::LaunchFailed,
                "Workflow runtime is unavailable",
            )
        })?;
        let engine = mgr.engine();
        if !engine.is_enabled() {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::LaunchFailed,
                legion_workflows::engine::WORKFLOWS_OFF_MESSAGE,
            ));
        }

        if ctx.stage == WorkflowBoardStageRunStage::Execute {
            launch_execute_stage(env, &engine, &ctx, card_id, input, &notify_project).await?
        } else {
            launch_review_stage(env, &engine, &ctx, card_id, input, &notify_project).await?
        }
    };
    settle_thread_if_ready(
        env.orchestrator,
        env.workflow_manager,
        res.thread_id.as_str(),
        &notify_project,
    )
    .await;
    if let Ok(conn) = env.orchestrator.sink().db().lock()
        && let Ok(detail) = get_card_detail(&conn, card_id)
    {
        res.revision = u64::try_from(detail.card.revision.max(1)).unwrap_or(res.revision);
    }
    Ok(res)
}

async fn resume_m3_stage(
    env: &StageLaunchEnv<'_>,
    ctx: &M3LaunchContext,
    stage: &legion_persistence::workflow_board_repo::types::StageRunRow,
) -> Result<WorkflowBoardStartStageResult, WorkflowBoardRequestError> {
    let detail = &ctx.exec.planning.card_detail;
    if ctx.stage == WorkflowBoardStageRunStage::Execute {
        {
            let conn = env
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            crate::workflow_board_stage_resources::reserve(&conn, &detail.card, stage, false)?;
        }
        crate::workflow_board_dispatch_packet::verify_execute_packet(env, stage, &ctx.ws_root)?;
    }
    resume_existing_stage_run(env, ctx.stage, detail, stage, &ctx.cfg).await
}

async fn launch_execute_stage(
    env: &StageLaunchEnv<'_>,
    engine: &std::sync::Arc<legion_workflows::WorkflowEngine>,
    ctx: &M3LaunchContext,
    card_id: &str,
    input: &WorkflowBoardStartStageInput,
    notify_project: &impl Fn(&str),
) -> Result<WorkflowBoardStartStageResult, WorkflowBoardRequestError> {
    let task_id = ctx
        .target_task_id
        .as_deref()
        .ok_or_else(|| internal_err("Missing target task_id"))?;
    let detail = &ctx.exec.planning.card_detail;
    let task_row = ctx
        .exec
        .planning
        .tasks
        .iter()
        .find(|t| t.task_id == task_id)
        .ok_or_else(|| internal_err("Target task row missing"))?;
    if let Some(recovered) = recover_accepted_execute(env, engine, ctx, notify_project)? {
        return Ok(recovered);
    }
    let stable_launch_key = ctx
        .pending
        .as_ref()
        .map(|run| run.stable_launch_key.clone())
        .or_else(|| input.stable_launch_key.clone())
        .unwrap_or_else(|| {
            format!(
                "board:{card_id}:execute:{task_id}:rev-{}:attempt-{}",
                detail.card.revision, ctx.next_attempt
            )
        });
    let mut prep = prepare_execute_brief_inputs(
        env,
        &ctx.exec,
        &ctx.cfg,
        task_id,
        Some(&ctx.snapshot_digest),
    )?;
    let baseline = execute_start_baseline(ctx)?;
    let testing_order = execute_order_start(ctx, task_id)?;
    let stage_run_row = stage_brief_and_upsert_run(
        env,
        detail,
        &ctx.cfg,
        "execute",
        Some(task_id),
        &prep.brief_filename,
        &prep.card_dir,
        &prep.markdown,
        &prep.brief_digest,
        &stable_launch_key,
        ctx.next_attempt,
        &ctx.now_iso,
    )?;
    crate::workflow_board_dispatch_packet::persist_execute_packet(
        env,
        &ctx.exec,
        &ctx.cfg,
        &stage_run_row,
        &mut prep,
        &ctx.now_iso,
    )?;
    if let Some(ref base) = baseline {
        save_execute_start_baseline(env, card_id, &prep.card_dir, &stage_run_row.id, base)?;
    }
    save_testing_order_start(env, &stage_run_row, testing_order.as_ref())?;
    ensure_card_verification_manifest(ctx, &prep.card_dir);

    let payload = build_execute_stage_payload(
        env,
        detail,
        &ctx.cfg,
        &ctx.snapshot_digest,
        card_id,
        task_id,
        task_row,
        &prep,
        &stable_launch_key,
    );
    crate::workflow_board::verify_objective_launch(env, card_id, task_id, &stable_launch_key)?;
    let (wf_run_id, thread_id) = launch_fresh_workflow_run(
        env,
        engine,
        legion_workflows::WORKFLOW_BOARD_EXECUTE_NAME,
        legion_workflows::WORKFLOW_BOARD_EXECUTE_VERSION,
        "execute",
        &stage_run_row.id,
        payload,
        &stable_launch_key,
    )
    .await?;
    finalize_execute_stage_claim(
        env,
        ctx,
        card_id,
        task_id,
        &stage_run_row.id,
        &wf_run_id,
        &thread_id,
        &prep.card_dir,
        notify_project,
    )
}

fn save_execute_start_baseline(
    env: &StageLaunchEnv<'_>,
    card_id: &str,
    card_dir: &Path,
    stage_id: &str,
    baseline: &crate::workflow_board_diff::WorktreeBaseline,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| crate::workflow_board_types::db_lock_err())?;
    save_task_baseline(&conn, card_id, card_dir, stage_id, baseline)
}

fn save_testing_order_start(
    env: &StageLaunchEnv<'_>,
    stage: &legion_persistence::workflow_board_repo::types::StageRunRow,
    capture: Option<&crate::workflow_board_testing_order::StartCapture>,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    crate::workflow_board_testing_order::save_start(&conn, stage, capture)
}

fn execute_order_start(
    ctx: &M3LaunchContext,
    task: &str,
) -> Result<Option<crate::workflow_board_testing_order::StartCapture>, WorkflowBoardRequestError> {
    if crate::workflow_board_testing_order::declaration(
        ctx.exec.planning.card_detail.card.plan_json.as_deref(),
        task,
    )?
    .is_none()
    {
        return Ok(None);
    }
    if ctx.exec.planning.card_detail.card.worktree_path.is_none()
        && matches!(
            ctx.cfg.workspace_strategy,
            WorkspaceStrategy::Worktree { .. }
        )
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            "Ordered native check evidence needs a prepared checkout before Execute",
        ));
    }
    let root = if let WorkspaceStrategy::ExistingWorktree {
        ref worktree_path, ..
    } = ctx.cfg.workspace_strategy
    {
        Path::new(worktree_path)
    } else {
        &ctx.ws_root
    };
    crate::workflow_board_testing_order::prepare_start(root, &ctx.exec, task)
}

fn execute_start_baseline(
    ctx: &M3LaunchContext,
) -> Result<Option<crate::workflow_board_diff::WorktreeBaseline>, WorkflowBoardRequestError> {
    if ctx.exec.planning.card_detail.card.worktree_path.is_none()
        && matches!(
            ctx.cfg.workspace_strategy,
            WorkspaceStrategy::Worktree { .. }
        )
    {
        if !crate::workflow_board_required_outputs::declarations(
            ctx.exec.planning.card_detail.card.plan_json.as_deref(),
            ctx.target_task_id.as_deref().unwrap_or(""),
        )?
        .is_empty()
        {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                "Required changed outputs need a prepared checkout before Execute. Prepare or select an existing worktree, then retry.",
            ));
        }
        return Ok(None);
    }
    let root = if let WorkspaceStrategy::ExistingWorktree {
        ref worktree_path, ..
    } = ctx.cfg.workspace_strategy
    {
        Path::new(worktree_path)
    } else {
        &ctx.ws_root
    };
    let mut baseline = capture_worktree_baseline(root);
    baseline.required_outputs = crate::workflow_board_required_outputs::capture(
        root,
        ctx.exec.planning.card_detail.card.plan_json.as_deref(),
        ctx.target_task_id.as_deref().unwrap_or(""),
    )?;
    Ok(Some(baseline))
}

fn recover_accepted_execute(
    env: &StageLaunchEnv<'_>,
    engine: &std::sync::Arc<legion_workflows::WorkflowEngine>,
    ctx: &M3LaunchContext,
    notify_project: &impl Fn(&str),
) -> Result<Option<WorkflowBoardStartStageResult>, WorkflowBoardRequestError> {
    let Some(pending) = ctx.pending.as_ref() else {
        return Ok(None);
    };
    let Some((run_id, thread_id)) =
        recover_pending_execute_run(env, engine, ctx, pending, notify_project)?
    else {
        return Ok(None);
    };
    let task_id = pending
        .task_id
        .as_deref()
        .ok_or_else(|| internal_err("Pending Execute task missing"))?;
    crate::workflow_board_dispatch_packet::verify_execute_packet(env, pending, &ctx.ws_root)?;
    let card_id = &pending.card_id;
    let card_dir = ensure_confined_card_dir(&ctx.ws_root, card_id)?;
    let mut recovered = finalize_execute_stage_claim(
        env,
        ctx,
        card_id,
        task_id,
        &pending.id,
        &run_id,
        &thread_id,
        &card_dir,
        notify_project,
    )?;
    recovered.resumed = true;
    Ok(Some(recovered))
}

fn recover_pending_execute_run(
    env: &StageLaunchEnv<'_>,
    engine: &std::sync::Arc<legion_workflows::WorkflowEngine>,
    ctx: &M3LaunchContext,
    pending: &legion_persistence::workflow_board_repo::types::StageRunRow,
    notify_project: &impl Fn(&str),
) -> Result<Option<(String, String)>, WorkflowBoardRequestError> {
    let Some(run) = engine
        .store()
        .run_by_key(
            legion_workflows::WORKFLOW_BOARD_EXECUTE_NAME,
            &pending.stable_launch_key,
        )
        .map_err(|error| internal_err(&error.to_string()))?
    else {
        return Ok(None);
    };
    if run.ended_at.is_none()
        && let Some(thread) = engine
            .store()
            .latest_thread(&run.run_id)
            .map_err(|error| internal_err(&error.to_string()))?
    {
        return Ok(Some((run.run_id, thread.thread_id)));
    }
    let message = format!(
        "Execute attempt `{}` has an unconfirmed workflow outcome (run `{}`). Inspect and reconcile that run before retrying; no second turn was started.",
        pending.id, run.run_id,
    );
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    link_stage_run_thread(
        &conn,
        &legion_persistence::workflow_board_repo::types::LinkStageRunThreadInput {
            id: &pending.id,
            status: "launching",
            thread_id: None,
            workflow_run_id: Some(&run.run_id),
            worktree_path: None,
            branch: None,
            last_error: Some(&message),
            ended_at: None,
        },
        &ctx.now_iso,
    )
    .map_err(map_repo_err)?;
    drop(conn);
    notify_project(&ctx.exec.planning.card_detail.card.project_id);
    Err(WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        message,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Commits worktree backfill, thread link, and task claim atomically after launch"
)]
fn finalize_execute_stage_claim(
    env: &StageLaunchEnv<'_>,
    ctx: &M3LaunchContext,
    card_id: &str,
    task_id: &str,
    stage_run_id: &str,
    wf_run_id: &str,
    thread_id: &str,
    prep_card_dir: &Path,
    notify_project: &impl Fn(&str),
) -> Result<WorkflowBoardStartStageResult, WorkflowBoardRequestError> {
    let detail = &ctx.exec.planning.card_detail;
    let latest_rev = {
        let conn = env
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let (wt_path, branch) = query_thread_workspace(&conn, thread_id);
        let done_iso = utc_now_iso();
        let newly_materialized = if let Some(ref wt) = wt_path
            && !wt.trim().is_empty()
        {
            let created =
                set_card_worktree_if_unset(&conn, card_id, wt, branch.as_deref(), &done_iso)
                    .unwrap_or(false);
            if created {
                copy_card_dir_if_new_worktree(prep_card_dir, Path::new(wt), card_id);
            }
            created
        } else {
            false
        };
        let claimed = ensure_execute_claim(&conn, ctx, task_id, stage_run_id, &done_iso)?;
        link_stage_run_thread(
            &conn,
            &legion_persistence::workflow_board_repo::types::LinkStageRunThreadInput {
                id: stage_run_id,
                status: "running",
                thread_id: Some(thread_id),
                workflow_run_id: Some(wf_run_id),
                worktree_path: wt_path.as_deref(),
                branch: branch.as_deref(),
                last_error: None,
                ended_at: None,
            },
            &done_iso,
        )
        .map_err(map_repo_err)?;
        let active_ws = resolve_card_workspace_root(&conn, &claimed.planning.card_detail.card)?;
        if let Ok(active_dir) = ensure_confined_card_dir(&active_ws, card_id) {
            if newly_materialized {
                sync_materialized_worktree_baseline_and_brief(
                    &conn,
                    &active_ws,
                    &active_dir,
                    card_id,
                    stage_run_id,
                    task_id,
                    &ctx.cfg,
                    &done_iso,
                )?;
            }
            let _ = sync_card_json_file(&active_dir, &claimed.planning.card_detail.card);
        }
        claimed.planning.card_detail.card.revision
    };
    notify_project(&detail.card.project_id);

    Ok(WorkflowBoardStartStageResult {
        effective_assurance: None,
        card_id: WorkflowCardId::new(card_id).map_err(|e| internal_err(&e.to_string()))?,
        revision: u64::try_from(latest_rev.max(1)).unwrap_or(1),
        stage: WorkflowBoardStageRunStage::Execute,
        task_id: Some(task_id.to_owned()),
        stage_run_id: WorkflowBoardStageRunId::new(stage_run_id)
            .map_err(|e| internal_err(&e.to_string()))?,
        run_id: Some(RunId::new(wf_run_id).map_err(|e| internal_err(&e.to_string()))?),
        thread_id: ThreadId::new(thread_id).map_err(|e| internal_err(&e.to_string()))?,
        resumed: false,
    })
}

fn ensure_execute_claim(
    conn: &rusqlite::Connection,
    ctx: &M3LaunchContext,
    task_id: &str,
    stage_run_id: &str,
    now_iso: &str,
) -> Result<
    legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail,
    WorkflowBoardRequestError,
> {
    let card_id = &ctx.exec.planning.card_detail.card.card_id;
    let current = get_card_execution_detail(conn, card_id).map_err(map_repo_err)?;
    if current.planning.tasks.iter().any(|task| {
        task.task_id == task_id
            && task.status == "in_progress"
            && task.active_stage_run_id.as_deref() == Some(stage_run_id)
    }) {
        return Ok(current);
    }
    claim_or_start_task(
        conn,
        &ClaimOrStartTaskInput {
            card_id,
            revision_id: &format!("rev-{}", Uuid::new_v4().simple()),
            expected_revision: ctx.expected_rev_i64,
            task_id,
            stage_run_id: Some(stage_run_id),
        },
        now_iso,
    )
    .map_err(map_repo_err)
}

async fn launch_review_stage(
    env: &StageLaunchEnv<'_>,
    engine: &std::sync::Arc<legion_workflows::WorkflowEngine>,
    ctx: &M3LaunchContext,
    card_id: &str,
    input: &WorkflowBoardStartStageInput,
    notify_project: &impl Fn(&str),
) -> Result<WorkflowBoardStartStageResult, WorkflowBoardRequestError> {
    let detail = &ctx.exec.planning.card_detail;
    let stable_launch_key = input.stable_launch_key.clone().unwrap_or_else(|| {
        format!(
            "board:{card_id}:review:rev-{}:attempt-{}",
            detail.card.revision, ctx.next_attempt
        )
    });
    let prep = prepare_review_brief_inputs(env, &ctx.exec, &ctx.cfg, &ctx.snapshot_digest)?;
    let source_capture =
        crate::workflow_board_snapshot::capture_check_source_inputs(&prep.ws_root)?;
    let stage_run_row = stage_brief_and_upsert_run(
        env,
        detail,
        &ctx.cfg,
        "review",
        None,
        &prep.brief_filename,
        &prep.card_dir,
        &prep.markdown,
        &prep.brief_digest,
        &stable_launch_key,
        ctx.next_attempt,
        &ctx.now_iso,
    )?;
    {
        let conn = env
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        legion_persistence::workflow_board_repo::review_source_captures::record_review_source_capture(&conn,&stage_run_row.id,&source_capture,&ctx.snapshot_digest,&ctx.now_iso).map_err(map_repo_err)?;
    }
    let payload = json!({
        "cardId": card_id,
        "projectId": detail.card.project_id,
        "title": detail.card.title,
        "briefMarkdown": prep.markdown,
        "briefPath": prep.brief_path,
        "specPath": prep.spec_path,
        "planPath": prep.card_dir.join("plan.md").to_string_lossy().into_owned(),
        "workspaceRoot": prep.ws_root.to_string_lossy().into_owned(),
        "worktreePath": detail.card.worktree_path,
        "effectiveAssurance": crate::workflow_board_assurance::from_config(&ctx.cfg,"review"),
        "modelSelection": ctx.cfg.model_selection,
        "runtimeMode": ctx.cfg.runtime_mode,
        "interactionMode": ctx.cfg.interaction_mode,
        "workspaceStrategy": ctx.cfg.workspace_strategy,
        "environmentId": env.environment_id,
        "stableLaunchKey": stable_launch_key,
        "productSnapshotDigest": ctx.snapshot_digest,
    });
    if legion_contracts::workflow_board::objective::is_objective_launch_key(&stable_launch_key) {
        crate::workflow_board::verify_objective_review_launch(env, card_id, &stable_launch_key)?;
    }
    let (wf_run_id, thread_id) = launch_fresh_workflow_run(
        env,
        engine,
        legion_workflows::WORKFLOW_BOARD_REVIEW_NAME,
        legion_workflows::WORKFLOW_BOARD_REVIEW_VERSION,
        "review",
        &stage_run_row.id,
        payload,
        &stable_launch_key,
    )
    .await?;
    finalize_fresh_stage_run(
        env,
        WorkflowBoardStageRunStage::Review,
        card_id,
        &detail.card.project_id,
        ctx.expected_rev_i64,
        "await_review",
        &stage_run_row.id,
        &wf_run_id,
        &thread_id,
        notify_project,
    )
}

fn ensure_card_verification_manifest(ctx: &M3LaunchContext, card_dir: &Path) {
    let (ws_root, planning, now_iso) = (&ctx.ws_root, &ctx.exec.planning, &ctx.now_iso);
    if crate::protected_inputs::load_verification_manifest(card_dir).is_none() {
        let _ = crate::protected_inputs::capture_and_save_verification_manifest(
            ws_root,
            card_dir,
            Some(planning),
            &[],
            now_iso,
        );
    }
}
