use super::{
    ClaimOrStartTaskInput, M3LaunchContext, Path, RunId, StageLaunchEnv, ThreadId, Uuid,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardStageRunId,
    WorkflowBoardStageRunStage, WorkflowBoardStartStageResult, WorkflowCardId, claim_or_start_task,
    copy_card_dir_if_new_worktree, db_lock_err, ensure_confined_card_dir,
    get_card_execution_detail, internal_err, link_stage_run_thread, map_repo_err,
    query_thread_workspace, resolve_card_workspace_root, set_card_worktree_if_unset,
    sync_card_json_file, sync_materialized_worktree_baseline_and_brief, utc_now_iso,
};

pub(super) fn recover_accepted_execute(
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

pub(super) fn recover_pending_execute_run(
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
pub(super) fn finalize_execute_stage_claim(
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
            if detail.card.worktree_path.is_none() {
                copy_card_dir_if_new_worktree(prep_card_dir, Path::new(wt), card_id)?;
            }
            set_card_worktree_if_unset(&conn, card_id, wt, branch.as_deref(), &done_iso)
                .map_err(map_repo_err)?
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

pub(super) fn ensure_execute_claim(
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
