use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::workflow_board_repo::check_source_captures::current_task_check_sources;
use legion_persistence::workflow_board_repo::product_governance::{
    validate_current_plan_product_governance, validate_greenfield_system_design,
};
use legion_persistence::workflow_board_repo::types::{LinkStageRunThreadInput, StageRunRow};
use legion_persistence::workflow_board_repo::types_m2::TaskContractRow;
use legion_persistence::workflow_board_repo::types_m3::{CardExecutionDetail, CompleteTaskInput};
use legion_persistence::workflow_board_repo::{
    WorkflowBoardRepoError, complete_task, effective_execute_plan_approval,
    get_card_execution_detail, link_stage_run_thread,
};
use rusqlite::Connection;
use uuid::Uuid;

use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_diff::{
    classify_contract_files, compute_turn_changed_files, load_task_baseline,
};
use crate::workflow_board_fs::{
    ensure_confined_card_dir, is_symlink_or_reparse_point, resolve_card_workspace_root,
    validate_artifact_key_strict,
};
use crate::workflow_board_journal::ensure_confined_deliverable_target;
use crate::workflow_board_snapshot::{
    capture_check_source_inputs, compute_product_snapshot_digest, is_board_metadata_relpath,
};
use crate::workflow_board_types::{internal, map_repo_err};

pub(crate) struct SettledExecuteAttempt {
    pub workspace_root: PathBuf,
    pub project_id: String,
    pub outcome: String,
}

pub(crate) fn settle_execute_attempt(
    conn: &Connection,
    stage: &StageRunRow,
    task_id: &str,
    reported_outcome: &str,
    error_message: Option<&str>,
    now: &str,
) -> Result<SettledExecuteAttempt, WorkflowBoardRequestError> {
    let card_id = &stage.card_id;
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| internal(error.to_string()))?;
    let exec = get_card_execution_detail(conn, card_id).map_err(map_repo_err)?;
    let card = &exec.planning.card_detail.card;
    let task = active_execute_task(&exec.planning.tasks, stage, task_id)?;
    let workspace_root = match stage.worktree_path.as_deref() {
        Some(path) => PathBuf::from(path),
        None => resolve_card_workspace_root(conn, card)?,
    };
    let card_dir = ensure_confined_card_dir(&workspace_root, card_id)?;
    let baseline = load_task_baseline(&card_dir, &stage.id);
    let changed = compute_turn_changed_files(&workspace_root, baseline.as_ref());
    let allowed: Vec<String> = serde_json::from_str(&task.files_allowed_json).unwrap_or_default();
    let forbidden: Vec<String> =
        serde_json::from_str(&task.files_forbidden_json).unwrap_or_default();
    let diff = classify_contract_files(&workspace_root, &changed, &allowed, &forbidden);
    let snapshot = compute_product_snapshot_digest(&workspace_root);
    let completion_problem = if reported_outcome == "completed"
        && diff.unexpected_files.is_empty()
        && diff.forbidden_files.is_empty()
    {
        if let Some(problem) =
            required_output_problem(&workspace_root, &task.expected_artifacts_json)
        {
            Some(problem)
        } else if let Some(problem) = completion_authority_problem(conn, &exec, stage, task_id)? {
            Some(problem)
        } else if let Some(problem) = crate::workflow_board_required_outputs::completion_problem(
            conn,
            &workspace_root,
            &card_dir,
            stage,
            card.plan_json.as_deref(),
            baseline
                .as_ref()
                .and_then(|baseline| baseline.required_outputs.as_ref()),
        )? {
            Some(problem)
        } else if let Some(problem) = crate::workflow_board_testing_order::completion_problem(
            conn,
            &workspace_root,
            &card_dir,
            stage,
            &exec,
        )? {
            Some(problem)
        } else {
            required_check_problem(conn, card_id, task, &workspace_root, &snapshot)?
        }
    } else {
        None
    };
    let outcome = if completion_problem.is_some() {
        "blocked"
    } else {
        reported_outcome
    };
    let updated = complete_task(
        conn,
        &CompleteTaskInput {
            card_id,
            revision_id: &format!("rev-{}", Uuid::new_v4().simple()),
            expected_revision: card.revision,
            task_id,
            outcome_status: outcome,
            stage_run_id: Some(&stage.id),
            thread_id: stage.thread_id.as_deref(),
            workflow_run_id: stage.workflow_run_id.as_deref(),
            diff_digest: Some(&diff.diff_digest),
            product_snapshot_digest: Some(&snapshot),
            error_message: completion_problem.as_deref().or(error_message),
            violation_id: Some(&format!("viol-{}", Uuid::new_v4().simple())),
            changed_files: &file_refs(&diff.changed_files),
            unexpected_files: &file_refs(&diff.unexpected_files),
            forbidden_files: &file_refs(&diff.forbidden_files),
        },
        now,
    )
    .map_err(map_repo_err)?;
    let task = updated
        .planning
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or_else(|| internal("Settled task is missing"))?;
    link_settled_attempt(conn, stage, task, now)?;
    tx.commit().map_err(|error| internal(error.to_string()))?;
    let card = &updated.planning.card_detail.card;
    // A failed projection refresh must not suppress notification of the committed attempt.
    let _ = sync_card_json_file(&card_dir, card);
    Ok(SettledExecuteAttempt {
        workspace_root,
        project_id: card.project_id.clone(),
        outcome: task.status.clone(),
    })
}

fn file_refs(paths: &[String]) -> Vec<&str> {
    paths.iter().map(String::as_str).collect()
}

fn completion_authority_problem(
    conn: &Connection,
    exec: &CardExecutionDetail,
    stage: &StageRunRow,
    task_id: &str,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let approvals = &exec.planning.card_detail.approvals;
    if effective_execute_plan_approval(exec.cli_import.is_some(), approvals)
        .is_none_or(|approval| approval.revision > stage.card_revision)
    {
        return Ok(Some(
            "The Execute attempt's Plan approval is stale or was replaced. Review the Plan and retry the task; its edits are preserved."
                .to_owned(),
        ));
    }
    match validate_current_plan_product_governance(conn, &stage.card_id)
        .and_then(|()| validate_greenfield_system_design(conn, &exec.planning, task_id))
    {
        Ok(()) => Ok(None),
        Err(
            WorkflowBoardRepoError::PreconditionFailed(reason)
            | WorkflowBoardRepoError::InvalidStateTransition(reason),
        ) => Ok(Some(reason)),
        Err(error) => Err(map_repo_err(error)),
    }
}

fn required_check_problem(
    conn: &Connection,
    card_id: &str,
    task: &TaskContractRow,
    workspace_root: &Path,
    snapshot: &str,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let Ok(commands) = serde_json::from_str::<Vec<Vec<String>>>(&task.verification_commands_json)
    else {
        return Ok(Some(
            "The task verification commands could not be read. Review and re-approve the Plan."
                .to_owned(),
        ));
    };
    if commands.is_empty() {
        return Ok(None);
    }
    let mut sources = Vec::with_capacity(commands.len());
    for command in commands {
        let argv_json =
            serde_json::to_string(&command).map_err(|error| internal(error.to_string()))?;
        let matches = current_task_check_sources(conn, card_id, &argv_json, snapshot)
            .map_err(map_repo_err)?;
        let Some(first) = matches.first() else {
            // Older task contracts can contain verification guidance without a planned check.
            continue;
        };
        if matches
            .iter()
            .all(|receipt| receipt.source_digest.is_none())
        {
            return Ok(Some(task_check_blocker(&first.check_id)));
        }
        sources.push((command, matches));
    }
    if sources.is_empty() {
        return Ok(None);
    }
    let captured = capture_check_source_inputs(workspace_root).ok();
    Ok(sources.iter().find_map(|(command, matches)| {
        let runner = std::cell::OnceCell::new();
        let current = captured.as_deref().is_some_and(|source| {
            matches.iter().any(|receipt| {
                receipt.source_digest.as_deref() == Some(source)
                    && crate::workflow_board_immutable_route::is_current(
                        conn,
                        card_id,
                        &receipt.check_id,
                        workspace_root,
                    )
                    .unwrap_or(false)
                    && receipt.runner_digest.as_ref().is_none_or(|expected| {
                        runner
                            .get_or_init(|| {
                                CheckLaunchIdentity::capture(workspace_root, &command[0]).ok()
                            })
                            .as_ref()
                            .is_some_and(|identity| &identity.digest == expected)
                    })
            })
        });
        (!current).then(|| task_check_blocker(&matches[0].check_id))
    }))
}

fn task_check_blocker(check_id: &str) -> String {
    format!(
        "Required check `{check_id}` needs a passing native receipt for the current source and Plan. Run the check before retrying the task."
    )
}

fn link_settled_attempt(
    conn: &Connection,
    stage: &StageRunRow,
    task: &TaskContractRow,
    now: &str,
) -> Result<(), WorkflowBoardRequestError> {
    link_stage_run_thread(
        conn,
        &LinkStageRunThreadInput {
            id: &stage.id,
            status: if task.status == "completed" {
                "completed"
            } else {
                "failed"
            },
            thread_id: stage.thread_id.as_deref(),
            workflow_run_id: stage.workflow_run_id.as_deref(),
            worktree_path: stage.worktree_path.as_deref(),
            branch: stage.branch.as_deref(),
            last_error: task
                .last_error
                .as_deref()
                .or(task.blocker_reason.as_deref()),
            ended_at: Some(now),
        },
        now,
    )
    .map(|_| ())
    .map_err(map_repo_err)
}

fn active_execute_task<'a>(
    tasks: &'a [TaskContractRow],
    stage: &StageRunRow,
    task_id: &str,
) -> Result<&'a TaskContractRow, WorkflowBoardRequestError> {
    let valid_stage = stage.stage == "execute"
        && stage.status == "running"
        && stage.task_id.as_deref() == Some(task_id);
    tasks
        .iter()
        .find(|task| {
            valid_stage
                && task.task_id == task_id
                && task.status == "in_progress"
                && task.active_stage_run_id.as_deref() == Some(stage.id.as_str())
        })
        .ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                "This Execute attempt no longer owns the task.",
            )
        })
}

fn required_output_problem(workspace_root: &Path, outputs_json: &str) -> Option<String> {
    let Ok(outputs) = serde_json::from_str::<Vec<String>>(outputs_json) else {
        return Some(
            "The task's required output list is invalid. Review the approved task contract."
                .to_owned(),
        );
    };
    for output in outputs {
        let present = validate_artifact_key_strict(&output)
            .ok()
            .filter(|path| !path.contains('*') && !is_board_metadata_relpath(path))
            .and_then(|path| {
                ensure_confined_deliverable_target(
                    workspace_root,
                    &workspace_root.join(path),
                    false,
                )
                .ok()
            })
            .and_then(|path| fs::symlink_metadata(path).ok())
            .is_some_and(|meta| meta.is_file() && !is_symlink_or_reparse_point(&meta));
        if !present {
            return Some(format!(
                "Required task output `{output}` is missing or is not a regular file in this worktree."
            ));
        }
    }
    None
}
