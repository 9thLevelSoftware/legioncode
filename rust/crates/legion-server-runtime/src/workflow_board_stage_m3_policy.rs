#![forbid(unsafe_code)]
//! Unsupported CLI policy gating, historical plan approval check, and blocked-task Execute errors.

use std::fs;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportPolicyStatus, WorkflowBoardCliImportUnsupportedPolicy,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardStartStageInput,
};
use legion_persistence::workflow_board_repo::acknowledge_card_policies;
use legion_persistence::workflow_board_repo::types_m2::TaskContractRow;
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use rusqlite::Connection;
use uuid::Uuid;

use crate::workflow_board_checks::sync_cli_policy_deliverables;
use crate::workflow_board_fs::{ensure_confined_card_dir, is_symlink_or_reparse_point};
use crate::workflow_board_types::map_repo_err;

/// Enforces or acknowledges unsupported adopted `.legion-cli` policies before Execute launch.
pub(crate) fn enforce_or_acknowledge_cli_policies(
    conn: &Connection,
    exec: &CardExecutionDetail,
    ws_root: &Path,
    card_id: &str,
    input: &WorkflowBoardStartStageInput,
    expected_rev_i64: i64,
    now_iso: &str,
) -> Result<Option<i64>, WorkflowBoardRequestError> {
    let Some(ref cli) = exec.cli_import else {
        return Ok(None);
    };
    let policies: Vec<WorkflowBoardCliImportUnsupportedPolicy> =
        serde_json::from_str(&cli.unsupported_policies_json).map_err(|_| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                "Imported execution policy metadata is unreadable; review it before dispatch",
            )
        })?;
    crate::workflow_board_assurance::require_supported_policies(&policies)?;
    let assurance_bound =
        legion_persistence::workflow_board_repo::component_assurance_evidence::has_bound_source(
            conn, card_id,
        )
        .map_err(map_repo_err)?;
    let unacked_blocking: Vec<String> = policies
        .iter()
        .filter(|p| {
            p.blocks_execution
                && p.status != WorkflowBoardCliImportPolicyStatus::Acknowledged
                && !(assurance_bound && p.category == "assurance" && p.key == "workflow.assurance")
        })
        .map(|p| p.key.clone())
        .collect();
    if unacked_blocking.is_empty() {
        return Ok(None);
    }

    if input.acknowledge_unsupported_policies != Some(true) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!(
                "Cannot start Execute while unsupported adopted CLI policies remain unacknowledged ({}); pass acknowledgeUnsupportedPolicies: true to acknowledge",
                unacked_blocking.join(", ")
            ),
        ));
    }

    let rev_id = format!("rev-ack-{}", Uuid::new_v4().simple());
    let (_, next_rev) = acknowledge_card_policies(
        conn,
        card_id,
        expected_rev_i64,
        &rev_id,
        input.acknowledged_policies.as_deref(),
        now_iso,
    )
    .map_err(map_repo_err)?;
    sync_cli_policy_deliverables(conn, ws_root, card_id, now_iso)?;
    Ok(Some(next_rev))
}

/// Surfaces blocked CLI root tasks (e.g. `TSK-0002`) explicitly when no dependency-ready task exists.
pub(crate) fn blocked_task_conflict_error(tasks: &[TaskContractRow]) -> WorkflowBoardRequestError {
    if let Some(blocked) = tasks.iter().find(|t| t.status == "blocked") {
        let reason = blocked
            .blocker_reason
            .as_deref()
            .or(blocked.last_error.as_deref())
            .unwrap_or("task is blocked");
        return WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "No dependency-ready task is available to execute; task `{}` is `blocked` ({reason})",
                blocked.task_id
            ),
        );
    }
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        "No dependency-ready task is available to execute",
    )
}

pub(crate) fn copy_card_dir_if_new_worktree(
    src_card_dir: &Path,
    new_ws_root: &Path,
    card_id: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let dst_card_dir = ensure_confined_card_dir(new_ws_root, card_id)?;
    if src_card_dir != dst_card_dir {
        copy_card_artifacts(src_card_dir, src_card_dir, &dst_card_dir)?;
    }
    Ok(())
}

fn copy_card_artifacts(
    source: &Path,
    directory: &Path,
    destination: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    use crate::workflow_board_fs::validate_artifact_key_strict;
    use crate::workflow_board_journal::ensure_confined_deliverable_target;
    use crate::workflow_board_types::internal;
    for entry in fs::read_dir(directory).map_err(|error| internal(error.to_string()))? {
        let entry = entry.map_err(|error| internal(error.to_string()))?;
        let from = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().ends_with(".tmp") || name.to_string_lossy().starts_with(".tmp-") {
            continue;
        }
        let relative = from
            .strip_prefix(source)
            .map_err(|error| internal(error.to_string()))?;
        let key = relative.to_string_lossy().replace('\\', "/");
        validate_artifact_key_strict(&key)?;
        let meta = fs::symlink_metadata(&from).map_err(|error| internal(error.to_string()))?;
        if is_symlink_or_reparse_point(&meta) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidArtifactKey,
                format!("Workflow artifact `{key}` must not be a symlink or directory junction"),
            ));
        }
        if meta.is_dir() {
            ensure_confined_deliverable_target(
                destination,
                &destination.join(relative).join(".copy-boundary"),
                true,
            )?;
            copy_card_artifacts(source, &from, destination)?;
        } else if meta.is_file() {
            let to =
                ensure_confined_deliverable_target(destination, &destination.join(relative), true)?;
            if to.exists() {
                if key != "card.json"
                    && fs::read(&from).map_err(|error| internal(error.to_string()))?
                        != fs::read(&to).map_err(|error| internal(error.to_string()))?
                {
                    return Err(WorkflowBoardRequestError::new(
                        WorkflowBoardRequestErrorCode::ExternalEditDetected,
                        format!(
                            "Workflow artifact `{key}` differs in the selected worktree. Reconcile the destination with the approved source before starting this stage."
                        ),
                    ));
                }
            } else {
                fs::copy(&from, &to).map_err(|error| {
                    internal(format!("Could not copy workflow artifact `{key}`: {error}"))
                })?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worktree_handoff_preserves_nested_artifacts() -> Result<(), Box<dyn std::error::Error>> {
        let temporary = tempfile::tempdir()?;
        let source = temporary.path().join("source");
        let root = temporary.path().join("worktree");
        fs::create_dir_all(source.join("wireframes/a/b/c"))?;
        fs::create_dir_all(&root)?;
        fs::write(source.join("wireframes/a/b/c/index.html"), "approved")?;
        copy_card_dir_if_new_worktree(&source, &root, "card")?;
        assert_eq!(
            fs::read_to_string(root.join(".legion/workflows/card/wireframes/a/b/c/index.html"))?,
            "approved"
        );
        fs::write(source.join("spec.md"), "approved specification")?;
        let target = root.join(".legion/workflows/card/spec.md");
        fs::write(&target, "older committed specification")?;
        let error = copy_card_dir_if_new_worktree(&source, &root, "card")
            .expect_err("a divergent target must block launch");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::ExternalEditDetected
        );
        assert_eq!(fs::read_to_string(target)?, "older committed specification");
        Ok(())
    }
}
