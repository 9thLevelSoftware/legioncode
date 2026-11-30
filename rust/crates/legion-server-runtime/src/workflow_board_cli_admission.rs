use crate::{
    workflow_board_cli_locks::{reject_active_run_markers, scan_cli_locks},
    workflow_board_cli_scan::{SOURCE_CAPTURE_VERSION, scan_cli_project},
    workflow_board_fs::is_symlink_or_reparse_point,
    workflow_board_stage_m3_preflight::M3LaunchContext,
};
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, is_valid_input_path,
};
use legion_persistence::workflow_board_repo::CliImportRow;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) fn reject_shared_source_marker(
    ctx: &M3LaunchContext,
    checkout: &str,
    expected_source: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(import) = &ctx.exec.cli_import else {
        return Ok(());
    };
    validate_source_checkout(
        &ctx.cfg.project.workspace_root,
        import,
        checkout,
        expected_source.unwrap_or(&import.source_digest),
    )
}

pub(super) fn reject_check_source_marker(
    conn: &rusqlite::Connection,
    card_id: &str,
    workspace: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(import) =
        legion_persistence::workflow_board_repo::get_cli_import_by_card(conn, card_id)
            .map_err(crate::workflow_board_types::map_repo_err)?
    else {
        return Ok(());
    };
    let root: String = conn.query_row(
        "SELECT workspace_root FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL",
        [&import.project_id], |row|row.get(0),
    ).map_err(|_|conflict("The imported source project is unavailable"))?;
    let checkout = workspace
        .to_str()
        .and_then(super::checkout_identity)
        .ok_or_else(|| conflict("The planned-check checkout identity could not be verified"))?;
    let expected =
        legion_persistence::workflow_board_repo::cli_source_revision::effective_source_digest(
            conn,
            card_id,
            &import.source_digest,
        )
        .map_err(crate::workflow_board_types::map_repo_err)?;
    validate_source_checkout(&root, &import, &checkout, &expected)
}

fn validate_source_checkout(
    root: &str,
    import: &CliImportRow,
    checkout: &str,
    expected_source: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let source = super::checkout_identity(root)
        .ok_or_else(|| conflict("The imported source checkout identity could not be verified"))?;
    if source != checkout {
        return Ok(());
    }
    if let Some((relative, directory)) =
        existing_source_dir(Path::new(root), &import.source_cli_dir)?
    {
        reject_source_markers(&directory, &relative)?;
    }
    validate_captured_source(Path::new(root), import, expected_source)
}

fn validate_captured_source(
    root: &Path,
    import: &CliImportRow,
    expected_source: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let provenance: serde_json::Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| source_conflict("The imported CLI source provenance cannot be read"))?;
    let Some(capture) = provenance.get("sourceInputManifest") else {
        // Earlier provenance can use a different aggregate digest algorithm.
        return Ok(());
    };
    if capture
        .get("captureVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(u64::from(SOURCE_CAPTURE_VERSION))
    {
        return Err(source_conflict(
            "The imported CLI source uses a different capture version",
        ));
    }
    if capture
        .get("sourceDigest")
        .and_then(serde_json::Value::as_str)
        != Some(&import.source_digest)
    {
        return Err(source_conflict(
            "The imported CLI source capture does not match its saved identity",
        ));
    }
    let current = scan_cli_project(
        root,
        Some(&import.source_cli_dir),
        Some(&import.source_cli_spec_id),
        None,
    )
    .map_err(|error| {
        source_conflict(&format!(
            "The imported CLI source could not be revalidated: {}",
            error.message
        ))
    })?;
    reject_active_run_markers(&current.active_locks)?;
    if provenance.get("adoption").is_some()
        && current.stale_locks.iter().any(|lock| {
            lock.kind
                == legion_contracts::workflow_board::WorkflowBoardCliImportLockKind::EngineLock
        })
    {
        return Err(source_conflict(
            "A stale CLI engine claim requires explicit CLI recovery before native progression",
        ));
    }
    if current.source_digest != expected_source {
        return Err(source_conflict("CLI source has changed since import"));
    }
    Ok(())
}

fn reject_source_markers(
    directory: &Path,
    relative: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let (active, _) = scan_cli_locks(directory, relative, None).map_err(|error| {
        conflict(&format!(
            "CLI run markers could not be safely inspected: {}",
            error.message
        ))
    })?;
    if active.is_empty() {
        return Ok(());
    }
    let paths = active
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Err(conflict(&format!(
        "Active or unverifiable CLI run marker in this source checkout: {paths}"
    )))
}

fn source_conflict(detail: &str) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        format!(
            "{detail}. Preview the CLI source to reconcile it or select a verified isolated worktree."
        ),
    )
}

fn existing_source_dir(
    root: &Path,
    relative: &str,
) -> Result<Option<(String, PathBuf)>, WorkflowBoardRequestError> {
    let relative = relative.trim().replace('\\', "/");
    if !is_valid_input_path(&relative) {
        return Err(conflict("The imported CLI source path is invalid"));
    }
    let mut directory = root.to_path_buf();
    for segment in relative.split('/') {
        directory.push(segment);
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.is_dir() && !is_symlink_or_reparse_point(&metadata) => {}
            Ok(_) => {
                return Err(conflict(
                    "The imported CLI source path is not a regular directory",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(conflict(&format!(
                    "The imported CLI source directory could not be inspected: {error}"
                )));
            }
        }
    }
    Ok(Some((relative, directory)))
}
fn conflict(detail: &str) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        format!(
            "{detail}. Stop or recover the run with Legion CLI, then retry this action; alternatively select a verified isolated worktree."
        ),
    )
}
