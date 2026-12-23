use std::fs;
use std::path::Path;

use legion_contracts::workflow_board::WorkflowBoardRequestError;
use legion_persistence::workflow_board_repo::check_source_captures::current_task_check_sources;
use legion_persistence::workflow_board_repo::product_governance::{
    validate_current_plan_product_governance, validate_greenfield_system_design,
};
use legion_persistence::workflow_board_repo::types::StageRunRow;
use legion_persistence::workflow_board_repo::types_m2::TaskContractRow;
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use legion_persistence::workflow_board_repo::{
    WorkflowBoardRepoError, effective_execute_plan_approval,
};
use rusqlite::Connection;

use super::{attempts_for, touches_allowed};
use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_diff::{
    WorktreeBaseline, compute_turn_changed_files, load_task_baseline,
};
use crate::workflow_board_fs::{is_symlink_or_reparse_point, validate_artifact_key_strict};
use crate::workflow_board_journal::ensure_confined_deliverable_target;
use crate::workflow_board_snapshot::{capture_check_source_inputs, is_board_metadata_relpath};
use crate::workflow_board_types::{internal, map_repo_err};

pub(super) enum CompletionProblem {
    Check(String),
    Other(String),
}

impl CompletionProblem {
    pub(super) fn into_message(self) -> String {
        match self {
            Self::Check(message) | Self::Other(message) => message,
        }
    }
}

pub(super) struct CompletionGates<'a> {
    pub(super) conn: &'a Connection,
    pub(super) exec: &'a CardExecutionDetail,
    pub(super) stage: &'a StageRunRow,
    pub(super) task: &'a TaskContractRow,
    pub(super) workspace_root: &'a Path,
    pub(super) card_dir: &'a Path,
    pub(super) baseline: Option<&'a WorktreeBaseline>,
    pub(super) snapshot: &'a str,
}

impl CompletionGates<'_> {
    /// Baselines are per attempt, so a retry that adds nothing may still build on earlier edits.
    pub(super) fn earlier_attempt_changed(&self, allowed: &[String]) -> bool {
        attempts_for(self.exec, &self.task.task_id)
            .filter(|run| run.id != self.stage.id && run.worktree_path == self.stage.worktree_path)
            .filter_map(|run| Some((run.attempt, load_task_baseline(self.card_dir, &run.id)?)))
            .min_by_key(|(attempt, _)| *attempt)
            .is_some_and(|(_, first)| {
                touches_allowed(
                    &compute_turn_changed_files(self.workspace_root, Some(&first)),
                    allowed,
                )
            })
    }

    pub(super) fn problem(
        &self,
        no_change: Option<String>,
    ) -> Result<Option<String>, WorkflowBoardRequestError> {
        Ok(self
            .evaluate(no_change)?
            .map(CompletionProblem::into_message))
    }

    /// Runs the check gate last, so a check problem means every other gate passed.
    pub(super) fn evaluate(
        &self,
        no_change: Option<String>,
    ) -> Result<Option<CompletionProblem>, WorkflowBoardRequestError> {
        if let Some(problem) = self.problem_before_checks(no_change)? {
            return Ok(Some(CompletionProblem::Other(problem)));
        }
        required_check_problem(
            self.conn,
            &self.exec.planning.card_detail.card.card_id,
            self.task,
            self.workspace_root,
            self.snapshot,
        )
        .map(|problem| problem.map(CompletionProblem::Check))
    }

    fn problem_before_checks(
        &self,
        no_change: Option<String>,
    ) -> Result<Option<String>, WorkflowBoardRequestError> {
        let Self {
            conn,
            exec,
            stage,
            task,
            workspace_root,
            card_dir,
            baseline,
            ..
        } = *self;
        let card = &exec.planning.card_detail.card;
        if let Some(problem) =
            required_output_problem(workspace_root, &task.expected_artifacts_json)
        {
            return Ok(Some(problem));
        }
        if let Some(problem) = completion_authority_problem(conn, exec, stage, &task.task_id)? {
            return Ok(Some(problem));
        }
        if let Some(problem) = crate::workflow_board_required_outputs::completion_problem(
            conn,
            workspace_root,
            card_dir,
            stage,
            card.plan_json.as_deref(),
            baseline.and_then(|baseline| baseline.required_outputs.as_ref()),
        )? {
            return Ok(Some(problem));
        }
        if no_change.is_some() {
            return Ok(no_change);
        }
        crate::workflow_board_testing_order::completion_problem(
            conn,
            workspace_root,
            card_dir,
            stage,
            exec,
        )
    }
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
        "Required check `{check_id}` has not passed on the current files. Run it under Planned checks; the task finishes by itself once its checks pass. If the check cannot pass yet, retry the task or return the Plan for revision."
    )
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
