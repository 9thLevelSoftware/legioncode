use super::{
    CheckLaunchIdentity, Orchestrator, Path, PathBuf, PreparedCheckRun, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, capture_check_source_inputs, compute_product_snapshot_digest,
    db_lock_err, ensure_confined_card_dir, get_card_detail, get_card_planning_detail, internal,
    is_valid_argv_command, map_repo_err, reconcile_card_and_snapshot,
    reconcile_evidence_source_captures, resolve_card_workspace_root, resolve_head_commit_sha,
    utc_now_iso, validate_current_plan_product_governance,
};

pub(super) fn manual_check_workspace(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<PathBuf, WorkflowBoardRequestError> {
    let card = get_card_detail(conn, card).map_err(map_repo_err)?.card;
    resolve_card_workspace_root(conn, &card)?
        .canonicalize()
        .map_err(|_| checkout_changed())
}

pub(super) fn checkout_changed() -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "The planned-check workspace changed or is unavailable. Refresh the card and run the check again.",
    )
}

pub(super) fn validate_frozen_preparation(
    root: &Path,
    argv: &[String],
    snapshot: &str,
    source: &str,
    expected_source: Option<&str>,
    identity: Option<&CheckLaunchIdentity>,
) -> Result<(), WorkflowBoardRequestError> {
    if expected_source.is_some_and(|expected| {
        expected != source || compute_product_snapshot_digest(root) != snapshot
    }) {
        return Err(internal("Verification source changed before dispatch"));
    }
    if let Some(identity) = identity {
        let current = CheckLaunchIdentity::capture(root, &argv[0])?;
        if current.digest != identity.digest {
            return Err(internal("Verification runner changed before dispatch"));
        }
    }
    Ok(())
}

pub(super) fn verify_check_runner_identity(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    program: &str,
    expected: &str,
    notify_project: &impl Fn(&str),
) -> Result<(), WorkflowBoardRequestError> {
    if CheckLaunchIdentity::capture(workspace_root, program)
        .is_ok_and(|current| current.digest == expected)
    {
        return Ok(());
    }
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    reconcile_evidence_source_captures(
        &conn,
        card_id,
        workspace_root,
        &utc_now_iso(),
        notify_project,
    )?;
    Err(WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ExternalEditDetected,
        "The planned check's executable or launch environment changed during the run. Rerun the check against the intended toolchain.",
    ))
}

pub(super) fn verify_check_source_inputs(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    project_id: &str,
    prepared_snapshot: &str,
    source_inputs: &str,
    notify_project: &impl Fn(&str),
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let commit_sha_before_snapshot = resolve_head_commit_sha(workspace_root);
    let observed_snapshot_digest = compute_product_snapshot_digest(workspace_root);
    let commit_sha = resolve_head_commit_sha(workspace_root);
    let observed_source_inputs = match capture_check_source_inputs(workspace_root) {
        Ok(capture) => capture,
        Err(error) => {
            reconcile_after_check_input_change(
                orchestrator,
                card_id,
                workspace_root,
                project_id,
                notify_project,
            )?;
            return Err(error);
        }
    };
    if observed_snapshot_digest != prepared_snapshot
        || commit_sha_before_snapshot != commit_sha
        || source_inputs != observed_source_inputs
    {
        reconcile_after_check_input_change(
            orchestrator,
            card_id,
            workspace_root,
            project_id,
            notify_project,
        )?;
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            "Workspace source changed while the planned check was running; rerun the check against the reconciled snapshot",
        ));
    }
    Ok(commit_sha)
}

pub(super) fn reconcile_after_check_input_change(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    project_id: &str,
    notify_project: &impl Fn(&str),
) -> Result<(), WorkflowBoardRequestError> {
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let _ = reconcile_card_and_snapshot(&conn, card_id, workspace_root, &utc_now_iso())?;
    drop(conn);
    notify_project(project_id);
    Ok(())
}

pub(crate) fn prepare_planned_check_run(
    orchestrator: &Orchestrator,
    card_id: &str,
    check_id: &str,
    expected_revision: Option<u64>,
    now_iso: &str,
    notify_project: &impl Fn(&str),
) -> Result<PreparedCheckRun, WorkflowBoardRequestError> {
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    if let Some(exp) = expected_revision
        && i64::try_from(exp).ok() != Some(card.revision)
    {
        let cur = u64::try_from(card.revision.max(1)).unwrap_or(1);
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::RevisionConflict,
            format!("Revision conflict on card `{card_id}`: expected {exp}, current {cur}"),
        )
        .with_current_revision(cur));
    }
    crate::workflow_board_assurance::require_card_supported(&conn, card_id)?;
    let ws_root = resolve_card_workspace_root(&conn, card)?;
    let immutable =
        crate::workflow_board_immutable_route::selected(card.plan_json.as_deref(), check_id)?
            .is_some();
    crate::workflow_board_assurance::require_check_controls(
        card.plan_json.as_deref(),
        check_id,
        &ws_root,
        immutable,
    )?;
    crate::workflow_board_assurance::require_check_plan_authority(
        &conn,
        card_id,
        card.plan_json.as_deref(),
    )?;
    crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
        &conn, card_id, &ws_root,
    )?;
    let (invalidated, prepared_snapshot) =
        reconcile_card_and_snapshot(&conn, card_id, &ws_root, now_iso)?;
    if invalidated {
        notify_project(&card.project_id);
    }
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    if matches!(card.status.as_str(), "paused" | "completed" | "shipped") {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!(
                "Cannot run planned check while card status is `{}`",
                card.status
            ),
        ));
    }
    validate_current_plan_product_governance(&conn, card_id).map_err(map_repo_err)?;
    let check = planning
        .planned_checks
        .iter()
        .find(|c| c.check_id == check_id)
        .ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Planned check `{check_id}` does not exist on card `{card_id}`"),
            )
        })?;
    let argv: Vec<String> = serde_json::from_str(&check.argv_json).map_err(|e| {
        internal(format!(
            "Invalid persisted argv_json on check `{check_id}`: {e}"
        ))
    })?;
    if !is_valid_argv_command(&argv) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Planned check `{check_id}` has unsafe or invalid argv command"),
        ));
    }
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    Ok(PreparedCheckRun {
        immutable_candidate: crate::workflow_board_immutable_route::selected(
            card.plan_json.as_deref(),
            check_id,
        )?,
        ws_root,
        card_dir,
        argv,
        card_revision: card.revision,
        project_id: card.project_id.clone(),
        prepared_snapshot,
        manual_checkout: None,
    })
}
