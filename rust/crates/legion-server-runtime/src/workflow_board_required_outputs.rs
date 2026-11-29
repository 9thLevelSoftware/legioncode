use std::collections::BTreeMap;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequiredOutputContent, WorkflowBoardRequiredTaskOutput,
    WorkflowBoardTaskContract,
};
use legion_workflows::sha256_prefixed;
use rusqlite::{Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};

use crate::workflow_board_diff_glob::path_matches_pattern;
use crate::workflow_board_fs::validate_artifact_key_strict;
use crate::workflow_board_journal::read_confined_digest_if_file;
use crate::workflow_board_snapshot::is_board_metadata_relpath;
use crate::workflow_board_types::internal;

use crate::workflow_board_task_file_capture::{
    TaskFileIdentity as OutputFileIdentity, file_identity,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RequiredOutputCapture {
    declaration_digest: String,
    files: BTreeMap<String, Option<OutputFileIdentity>>,
}

pub(crate) fn declarations(
    plan_json: Option<&str>,
    task_id: &str,
) -> Result<Vec<WorkflowBoardRequiredTaskOutput>, WorkflowBoardRequestError> {
    let Some(raw) = plan_json else {
        return Ok(Vec::new());
    };
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| internal(error.to_string()))?;
    let Some(task) = value["tasks"].as_array().and_then(|tasks| {
        tasks
            .iter()
            .find(|task| task["taskId"].as_str() == Some(task_id))
    }) else {
        return Ok(Vec::new());
    };
    if task.get("requiredOutputs").is_none() {
        return Ok(Vec::new());
    }
    let task: WorkflowBoardTaskContract = serde_json::from_value(task.clone())
        .map_err(|error| internal(format!("Required output declarations are invalid: {error}")))?;
    validate_task_outputs(&task)?;
    Ok(task.required_outputs.unwrap_or_default())
}

pub(crate) fn validate_task_outputs(
    task: &WorkflowBoardTaskContract,
) -> Result<(), WorkflowBoardRequestError> {
    for output in task.required_outputs.iter().flatten() {
        validate_artifact_key_strict(&output.path)?;
        if is_board_metadata_relpath(&output.path)
            || !task
                .files_allowed
                .iter()
                .any(|allowed| path_matches_pattern(&output.path, allowed))
            || task
                .files_forbidden
                .iter()
                .flatten()
                .any(|forbidden| path_matches_pattern(&output.path, forbidden))
        {
            return Err(
                legion_contracts::workflow_board::WorkflowBoardRequestError::new(
                    legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidInput,
                    format!(
                        "Required output `{}` must be an allowed task file outside workflow metadata",
                        output.path
                    ),
                ),
            );
        }
    }
    Ok(())
}

fn declaration_digest(
    outputs: &[WorkflowBoardRequiredTaskOutput],
) -> Result<String, WorkflowBoardRequestError> {
    serde_json::to_vec(outputs)
        .map(|bytes| sha256_prefixed(&bytes))
        .map_err(|error| internal(error.to_string()))
}

pub(crate) fn capture(
    root: &Path,
    plan_json: Option<&str>,
    task_id: &str,
) -> Result<Option<RequiredOutputCapture>, WorkflowBoardRequestError> {
    let outputs = declarations(plan_json, task_id)?;
    if outputs.is_empty() {
        return Ok(None);
    }
    let files = outputs
        .iter()
        .map(|output| Ok((output.path.clone(), file_identity(root, &output.path)?)))
        .collect::<Result<_, WorkflowBoardRequestError>>()?;
    Ok(Some(RequiredOutputCapture {
        declaration_digest: declaration_digest(&outputs)?,
        files,
    }))
}

pub(crate) fn completion_problem(
    conn: &Connection,
    root: &Path,
    card_dir: &Path,
    stage: &legion_persistence::workflow_board_repo::types::StageRunRow,
    plan_json: Option<&str>,
    capture: Option<&RequiredOutputCapture>,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let outputs = declarations(plan_json, stage.task_id.as_deref().unwrap_or(""))?;
    if outputs.is_empty() {
        return Ok(None);
    }
    let missing = || {
        Some("Required output start capture is missing, changed, or does not match the approved declaration. Review and retry this task.".to_owned())
    };
    let Some(capture) = capture else {
        return Ok(missing());
    };
    let key = format!("baselines/{}.json", stage.id);
    let expected:Option<String>=conn.query_row("SELECT expected_digest FROM workflow_board_write_journal WHERE card_id=?2 AND replace(target_path,char(92),'/') LIKE '%' || ?1 AND status='committed' AND operation='write' ORDER BY created_at DESC,id DESC LIMIT 1",rusqlite::params![format!("/{key}"),stage.card_id],|row|row.get(0)).optional().map_err(|error|internal(error.to_string()))?;
    if expected.is_none()
        || read_confined_digest_if_file(card_dir, &card_dir.join(&key))
            .ok()
            .flatten()
            .as_ref()
            != expected.as_ref()
        || capture.declaration_digest != declaration_digest(&outputs)?
    {
        return Ok(missing());
    }
    let mut observed = BTreeMap::new();
    for output in outputs {
        let Some(start) = capture.files.get(&output.path) else {
            return Ok(missing());
        };
        let Ok(Some(current)) = file_identity(root, &output.path) else {
            return Ok(Some(format!(
                "Required output `{}` is missing or its confined regular file could not be captured.",
                output.path
            )));
        };
        if output.content == WorkflowBoardRequiredOutputContent::Nonempty && current.bytes == 0 {
            return Ok(Some(format!("Required output `{}` is empty.", output.path)));
        }
        if start.as_ref() == Some(&current) {
            return Ok(Some(format!(
                "Required output `{}` is unchanged from this task's start capture.",
                output.path
            )));
        }
        observed.insert(output.path, current);
    }
    persist_result(
        conn,
        card_dir,
        stage,
        capture,
        expected.as_deref().unwrap_or(""),
        &observed,
    )?;
    Ok(None)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RequiredOutputResult<'a> {
    stage_run_id: &'a str,
    task_id: Option<&'a str>,
    declaration_digest: &'a str,
    start_capture_digest: &'a str,
    observed: &'a BTreeMap<String, OutputFileIdentity>,
    scope: &'static str,
}

fn persist_result(
    conn: &Connection,
    card_dir: &Path,
    stage: &legion_persistence::workflow_board_repo::types::StageRunRow,
    capture: &RequiredOutputCapture,
    start_capture_digest: &str,
    observed: &BTreeMap<String, OutputFileIdentity>,
) -> Result<(), WorkflowBoardRequestError> {
    let result = RequiredOutputResult {
        stage_run_id: &stage.id,
        task_id: stage.task_id.as_deref(),
        declaration_digest: &capture.declaration_digest,
        start_capture_digest,
        observed,
        scope: "fileBytesOnly",
    };
    let bytes = serde_json::to_vec_pretty(&result).map_err(|error| internal(error.to_string()))?;
    let writes = [crate::workflow_board_journal::JournaledWriteSpec {
        key: format!("baselines/{}.outputs.json", stage.id),
        expected_digest: sha256_prefixed(&bytes),
        bytes,
        revision: None,
    }];
    crate::workflow_board_journal::execute_journaled_writes(
        conn,
        &stage.card_id,
        card_dir,
        &writes,
        &crate::outbox_state::utc_now_iso(),
        |_| Ok(()),
    )
}
