use std::path::PathBuf;

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::workflow_board_repo::types::{LinkStageRunThreadInput, StageRunRow};
use legion_persistence::workflow_board_repo::types_m2::TaskContractRow;
use legion_persistence::workflow_board_repo::types_m3::{CardExecutionDetail, CompleteTaskInput};
use legion_persistence::workflow_board_repo::{
    attempt_held_by_check, complete_task, complete_unchanged_task, get_card_execution_detail,
    link_stage_run_thread, mark_attempt_held_by_check, settle_held_task,
};
use rusqlite::Connection;
use uuid::Uuid;

use crate::git_checkpoints_cli::is_git_workspace;
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_diff::{
    classify_contract_files, compute_turn_changed_files, load_task_baseline,
};
use crate::workflow_board_diff_glob::path_matches_pattern;
use crate::workflow_board_fs::{ensure_confined_card_dir, resolve_card_workspace_root};
use crate::workflow_board_snapshot::compute_product_snapshot_digest;
use crate::workflow_board_types::{internal, map_repo_err};

mod completion_gates;

use completion_gates::{CompletionGates, CompletionProblem};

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
    report: Option<&str>,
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
        let gates = CompletionGates {
            conn,
            exec: &exec,
            stage,
            task,
            workspace_root: &workspace_root,
            card_dir: &card_dir,
            baseline: baseline.as_ref(),
            snapshot: &snapshot,
        };
        let unchanged = is_git_workspace(&workspace_root)
            && !touches_allowed(&changed, &allowed)
            && !gates.earlier_attempt_changed(&allowed);
        gates.evaluate(unchanged.then(|| no_change_problem(report)))?
    } else {
        None
    };
    let held_by_check = matches!(completion_problem, Some(CompletionProblem::Check(_)));
    let completion_problem = completion_problem.map(CompletionProblem::into_message);
    let outcome = if completion_problem.is_some() {
        "blocked"
    } else {
        reported_outcome
    };
    let revision_id = format!("rev-{}", Uuid::new_v4().simple());
    let updated = complete_task(
        conn,
        &CompleteTaskInput {
            card_id,
            revision_id: &revision_id,
            expected_revision: card.revision,
            task_id,
            outcome_status: outcome,
            stage_run_id: Some(&stage.id),
            thread_id: stage.thread_id.as_deref(),
            workflow_run_id: stage.workflow_run_id.as_deref(),
            diff_digest: Some(&diff.diff_digest),
            product_snapshot_digest: Some(&snapshot),
            error_message: completion_problem
                .as_deref()
                .or(report.filter(|_| outcome != "completed")),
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
    if held_by_check {
        mark_attempt_held_by_check(conn, &revision_id, &stage.id).map_err(map_repo_err)?;
    }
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

/// Finishes tasks whose agent reported completion and whose only gap was a planned check that
/// has now passed. Every completion gate runs again on the current files.
pub(crate) fn finish_tasks_held_by_checks(
    conn: &Connection,
    card_id: &str,
    now: &str,
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let mut exec = get_card_execution_detail(conn, card_id).map_err(map_repo_err)?;
    let blocked: Vec<String> = exec
        .planning
        .tasks
        .iter()
        .filter(|task| task.status == "blocked")
        .map(|task| task.task_id.clone())
        .collect();
    for task_id in blocked {
        settle_held_attempt(conn, &exec, &task_id, now)?;
        exec = get_card_execution_detail(conn, card_id).map_err(map_repo_err)?;
    }
    Ok(exec)
}

fn settle_held_attempt(
    conn: &Connection,
    exec: &CardExecutionDetail,
    task_id: &str,
    now: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let card = &exec.planning.card_detail.card;
    let Some(task) = exec
        .planning
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
    else {
        return Ok(());
    };
    let Some(stage) = attempts_for(exec, task_id).max_by_key(|run| run.attempt) else {
        return Ok(());
    };
    if card.stage != "execute"
        || !matches!(card.status.as_str(), "active" | "blocked")
        || !attempt_held_by_check(conn, &card.card_id, task_id, &stage.id).map_err(map_repo_err)?
    {
        return Ok(());
    }
    let workspace_root = resolve_card_workspace_root(conn, card)?;
    let card_dir = ensure_confined_card_dir(&workspace_root, &card.card_id)?;
    let baseline = load_task_baseline(&card_dir, &stage.id);
    let changed = compute_turn_changed_files(&workspace_root, baseline.as_ref());
    let allowed: Vec<String> = serde_json::from_str(&task.files_allowed_json).unwrap_or_default();
    let forbidden: Vec<String> =
        serde_json::from_str(&task.files_forbidden_json).unwrap_or_default();
    let diff = classify_contract_files(&workspace_root, &changed, &allowed, &forbidden);
    let snapshot = compute_product_snapshot_digest(&workspace_root);
    let problem = if diff.unexpected_files.is_empty() && diff.forbidden_files.is_empty() {
        let gates = CompletionGates {
            conn,
            exec,
            stage,
            task,
            workspace_root: &workspace_root,
            card_dir: &card_dir,
            baseline: baseline.as_ref(),
            snapshot: &snapshot,
        };
        let unchanged = is_git_workspace(&workspace_root)
            && !touches_allowed(&changed, &allowed)
            && !gates.earlier_attempt_changed(&allowed);
        gates.problem(unchanged.then(|| no_change_problem(None)))?
    } else {
        // Another task or a person may own these edits, so this records no violation.
        Some(
            "Files outside this task's limits changed after its attempt. Review them, then retry the task."
                .to_owned(),
        )
    };
    if problem.is_some() && problem == task.blocker_reason {
        return Ok(());
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| internal(error.to_string()))?;
    let settled = settle_held_task(
        conn,
        &CompleteTaskInput {
            card_id: &card.card_id,
            revision_id: &format!("rev-{}", Uuid::new_v4().simple()),
            expected_revision: card.revision,
            task_id,
            outcome_status: if problem.is_some() {
                "blocked"
            } else {
                "completed"
            },
            stage_run_id: Some(&stage.id),
            thread_id: stage.thread_id.as_deref(),
            workflow_run_id: stage.workflow_run_id.as_deref(),
            diff_digest: Some(&diff.diff_digest),
            product_snapshot_digest: Some(&snapshot),
            error_message: problem.as_deref(),
            violation_id: None,
            changed_files: &file_refs(&diff.changed_files),
            unexpected_files: &[],
            forbidden_files: &[],
        },
        now,
    )
    .map_err(map_repo_err)?;
    let settled = settled
        .planning
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or_else(|| internal("Settled task is missing"))?;
    link_settled_attempt(conn, stage, settled, now)?;
    tx.commit().map_err(|error| internal(error.to_string()))
}

/// Records a person's confirmation that a stopped task needs no change, behind the same gates
/// as any other completion.
pub(crate) fn complete_without_changes(
    conn: &Connection,
    card_id: &str,
    expected_revision: i64,
    task_id: &str,
    confirmed_by: &str,
    now: &str,
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let refuse = |message: String| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            message,
        )
    };
    let exec = get_card_execution_detail(conn, card_id).map_err(map_repo_err)?;
    let task = exec
        .planning
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or_else(|| refuse(format!("Task `{task_id}` was not found.")))?;
    let stage = attempts_for(&exec, task_id)
        .max_by_key(|run| run.attempt)
        .ok_or_else(|| refuse(format!("Task `{task_id}` has not been attempted.")))?;
    let workspace_root = resolve_card_workspace_root(conn, &exec.planning.card_detail.card)?;
    let card_dir = ensure_confined_card_dir(&workspace_root, card_id)?;
    let snapshot = compute_product_snapshot_digest(&workspace_root);
    let baseline = load_task_baseline(&card_dir, &stage.id);
    let gates = CompletionGates {
        conn,
        exec: &exec,
        stage,
        task,
        workspace_root: &workspace_root,
        card_dir: &card_dir,
        baseline: baseline.as_ref(),
        snapshot: &snapshot,
    };
    if let Some(problem) = gates.problem(None)? {
        return Err(refuse(problem));
    }
    let completed = complete_unchanged_task(
        conn,
        &CompleteTaskInput {
            card_id,
            revision_id: &format!("rev-{}", Uuid::new_v4().simple()),
            expected_revision,
            task_id,
            outcome_status: "completed",
            stage_run_id: Some(&stage.id),
            thread_id: stage.thread_id.as_deref(),
            workflow_run_id: stage.workflow_run_id.as_deref(),
            diff_digest: None,
            product_snapshot_digest: Some(&snapshot),
            error_message: None,
            violation_id: None,
            changed_files: &[],
            unexpected_files: &[],
            forbidden_files: &[],
        },
        confirmed_by,
        now,
    )
    .map_err(map_repo_err)?;
    let settled = completed
        .planning
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or_else(|| refuse(format!("Task `{task_id}` was not found.")))?;
    link_settled_attempt(conn, stage, settled, now)?;
    get_card_execution_detail(conn, card_id).map_err(map_repo_err)
}

fn attempts_for<'a>(
    exec: &'a CardExecutionDetail,
    task_id: &'a str,
) -> impl Iterator<Item = &'a StageRunRow> {
    exec.planning
        .card_detail
        .stage_runs
        .iter()
        .filter(move |run| run.stage == "execute" && run.task_id.as_deref() == Some(task_id))
}

fn touches_allowed(changed: &[String], allowed: &[String]) -> bool {
    changed
        .iter()
        .any(|path| allowed.iter().any(|pat| path_matches_pattern(path, pat)))
}

fn no_change_problem(report: Option<&str>) -> String {
    let next = "Retry the task, or complete it without changes if nothing needs to change.";
    match report {
        Some(report) => {
            format!("This attempt changed no allowed file. {next} Agent report: {report}")
        }
        None => format!("This attempt changed no allowed file. {next}"),
    }
}

fn file_refs(paths: &[String]) -> Vec<&str> {
    paths.iter().map(String::as_str).collect()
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
