#![forbid(unsafe_code)]
//! Task contract, spec extraction, and historical approval parsing for `.legion-cli/` imports.

#[path = "workflow_board_cli_task_controls.rs"]
mod task_controls;

use std::fs;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCliImportMissingLogNote,
    WorkflowBoardRequestError, WorkflowBoardTaskStatus, WorkflowBoardTaskTestingMethod,
    is_valid_non_git_artifact_key,
};
use serde_json::Value;

use crate::workflow_board_cli_scan::ScannedTask;
use crate::workflow_board_cli_scan_meta::{ScannedExecutionState, read_markdown_file, yaml_err};
use crate::workflow_board_fs::is_git_segment;

pub(crate) fn str_field(val: Option<&Value>, key: &str) -> Option<String> {
    val.and_then(|v| v.get(key))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) struct ScannedSpecContent {
    pub source_spec: Value,
    pub title: String,
    pub brief: String,
    pub acceptance_criteria: Vec<WorkflowBoardAcceptanceCriterion>,
    pub constraints: Vec<String>,
}

pub(crate) fn extract_spec_content(
    spec_id: &str,
    source_path: &str,
    fm: Option<&Value>,
    body: Option<&str>,
) -> Result<ScannedSpecContent, WorkflowBoardRequestError> {
    let title = str_field(fm, "title").unwrap_or_else(|| spec_id.to_owned());
    let brief = str_field(fm, "problem")
        .or_else(|| {
            body.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("Imported CLI specification `{spec_id}`"));
    let acceptance_criteria = extract_spec_acceptance(source_path, fm)?;
    let mut constraints: Vec<String> = fm
        .and_then(|v| v.get("mustNotChange"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        });
    if constraints.is_empty() {
        constraints
            .push(legion_contracts::workflow_board::CLI_IMPORT_DEFAULT_CONSTRAINT.to_owned());
    }
    Ok(ScannedSpecContent {
        source_spec: serde_json::json!({"path":source_path,"frontmatter":fm}),
        title,
        brief,
        acceptance_criteria,
        constraints,
    })
}

fn extract_spec_acceptance(
    source_path: &str,
    frontmatter: Option<&Value>,
) -> Result<Vec<WorkflowBoardAcceptanceCriterion>, WorkflowBoardRequestError> {
    let Some(items) = frontmatter
        .and_then(|value| value.get("acceptance"))
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };
    let mut criteria = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let condition = item
            .get("notApplicableWhen")
            .map(|value| {
                value
                    .as_str()
                    .map(str::trim)
                    .filter(|text| !text.is_empty() && text.len() <= 8192)
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        yaml_err(
                            source_path,
                            &format!(
                                "acceptance[{index}].notApplicableWhen requires 1–8192 UTF-8 bytes"
                            ),
                        )
                    })
            })
            .transpose()?;
        let id = str_field(Some(item), "id");
        let text = str_field(Some(item), "statement");
        if let (Some(id), Some(text)) = (id, text) {
            criteria.push(WorkflowBoardAcceptanceCriterion {
                id,
                text,
                not_applicable_when: condition,
                kind: criterion_enum(source_path, item, index, "kind")?,
                priority: criterion_enum(source_path, item, index, "priority")?,
            });
        } else if condition.is_some() {
            return Err(yaml_err(
                source_path,
                &format!(
                    "acceptance[{index}].notApplicableWhen requires a criterion ID and statement"
                ),
            ));
        }
    }
    Ok(criteria)
}

fn criterion_enum<T: serde::de::DeserializeOwned>(
    source_path: &str,
    item: &Value,
    index: usize,
    field: &str,
) -> Result<Option<T>, WorkflowBoardRequestError> {
    item.get(field)
        .map(|value| {
            serde_json::from_value(value.clone()).map_err(|_| {
                yaml_err(
                    source_path,
                    &format!("acceptance[{index}].{field} is not a supported value"),
                )
            })
        })
        .transpose()
}

pub(crate) fn scan_tasks(
    cli_root: &Path,
    cli_rel: &str,
    exec_state: &ScannedExecutionState,
    exec_missing_note: Option<&WorkflowBoardCliImportMissingLogNote>,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(Vec<ScannedTask>, Vec<String>), WorkflowBoardRequestError> {
    let mut tasks = Vec::new();
    let mut paths = Vec::new();
    let tasks_dir = cli_root.join("tasks");
    let Ok(entries) = fs::read_dir(&tasks_dir) else {
        return Ok((tasks, paths));
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("md"))
        })
        .collect();
    files.sort_by_key(std::fs::DirEntry::file_name);

    for entry in files {
        let (task, rel) = parse_single_task(
            &entry.path(),
            cli_rel,
            exec_state,
            exec_missing_note,
            digest_parts,
        )?;
        paths.push(rel);
        tasks.push(task);
    }
    Ok((tasks, paths))
}

fn parse_single_task(
    path: &Path,
    cli_rel: &str,
    exec_state: &ScannedExecutionState,
    exec_missing_note: Option<&WorkflowBoardCliImportMissingLogNote>,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(ScannedTask, String), WorkflowBoardRequestError> {
    let name = path
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let rel = format!("{cli_rel}/tasks/{name}");
    let Some((Some(fm), body)) = read_markdown_file(path, &rel, digest_parts)? else {
        return Err(yaml_err(
            &rel,
            "task markdown must contain YAML frontmatter",
        ));
    };
    let id = str_field(Some(&fm), "id").unwrap_or_else(|| name.trim_end_matches(".md").to_owned());
    let title = str_field(Some(&fm), "title").unwrap_or_else(|| id.clone());
    let status_str = str_field(Some(&fm), "status").unwrap_or_else(|| "todo".to_owned());
    let status = match status_str.as_str() {
        "pending" => WorkflowBoardTaskStatus::Pending,
        "in_progress" => WorkflowBoardTaskStatus::InProgress,
        "blocked" => WorkflowBoardTaskStatus::Blocked,
        "completed" => WorkflowBoardTaskStatus::Completed,
        "failed" => WorkflowBoardTaskStatus::Failed,
        "skipped" => WorkflowBoardTaskStatus::Skipped,
        _ => WorkflowBoardTaskStatus::Todo,
    };
    let priority = str_field(Some(&fm), "priority").unwrap_or_else(|| "P1".to_owned());
    let parent_id = str_field(Some(&fm), "parentId");
    let blocked_by = str_vec(fm.get("blockedBy"));
    let blocks = str_vec(fm.get("blocks"));
    let contract = fm.get("contract");
    let (files_allowed, mut contract_refusal) = task_allowlist(contract, &rel);
    let forbidden = task_controls::forbidden(contract, &files_allowed);
    let commands = task_controls::commands(contract);
    if contract_refusal.is_none() {
        contract_refusal = forbidden
            .as_ref()
            .err()
            .or_else(|| commands.as_ref().err())
            .map(|reason| format!("{rel}: contract.{reason}; native import is blocked"));
    }
    let files_forbidden = forbidden.unwrap_or_default();
    let verification_commands_present = commands.as_ref().is_ok_and(Option::is_some);
    let verification_commands = commands.unwrap_or_default().unwrap_or_default();
    let expected_artifacts = str_vec(contract.and_then(|c| c.get("expectedArtifacts")));
    let max_files_touched = contract
        .and_then(|c| c.get("maxFilesTouched"))
        .and_then(Value::as_i64);
    let notes = str_field(Some(&fm), "notes");
    let acceptance_ids = extract_acceptance_ids(notes.as_deref(), &body);

    let mut task_missing_notes = Vec::new();
    let mut blocker_summary = None;
    if status == WorkflowBoardTaskStatus::Blocked {
        blocker_summary = exec_state
            .blocker
            .clone()
            .or_else(|| Some(format!("Task `{id}` is blocked")));
        if let Some(note) = exec_missing_note {
            let mut cloned = note.clone();
            cloned.task_id = Some(id.clone());
            task_missing_notes.push(cloned);
        }
    }

    Ok((
        ScannedTask {
            source_document: fm.clone(),
            source_path: rel.clone(),
            contract_refusal,
            source_spec_id: str_field(Some(&fm), "specId"),
            source_verification_commands: str_vec(
                contract.and_then(|c| c.get("verificationCommands")),
            ),
            id,
            title,
            status,
            priority,
            parent_id,
            blocked_by,
            blocks,
            files_allowed,
            files_forbidden,
            expected_artifacts,
            verification_commands,
            verification_commands_present,
            testing_method: WorkflowBoardTaskTestingMethod::TestFirst,
            acceptance_ids,
            blocker_summary,
            notes,
            max_files_touched,
            missing_log_notes: task_missing_notes,
        },
        rel,
    ))
}

fn task_allowlist(contract: Option<&Value>, source: &str) -> (Vec<String>, Option<String>) {
    let fail = |field: String, message: &str| {
        (
            Vec::new(),
            Some(format!(
                "{source}: contract.filesAllowed{field}: {message}; native import is blocked without an exact executable file scope"
            )),
        )
    };
    let Some(paths) = contract
        .and_then(|value| value.get("filesAllowed"))
        .and_then(Value::as_array)
    else {
        return fail(
            String::new(),
            "expected a nonempty array of concrete repository-relative paths",
        );
    };
    if paths.is_empty() {
        return fail(
            String::new(),
            "empty source allowlist is not supported by native task contracts",
        );
    }
    let mut allowed = Vec::with_capacity(paths.len());
    for (index, value) in paths.iter().enumerate() {
        let Some(path) = value.as_str().filter(|path| supported_concrete_path(path)) else {
            return fail(format!("[{index}]"), "invalid or unsupported concrete path");
        };
        allowed.push(path.to_owned());
    }
    (allowed, None)
}

fn supported_concrete_path(path: &str) -> bool {
    path == path.trim()
        && is_valid_non_git_artifact_key(path)
        && !path.contains(['*', '?', '[', ']'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|segment| {
            let normalized = segment.trim_end_matches(['.', ' ']);
            !normalized.is_empty()
                && !matches!(normalized, "." | "..")
                && !is_git_segment(segment)
                && !normalized.split_once('~').is_some_and(|(prefix, suffix)| {
                    !prefix.is_empty()
                        && prefix.chars().count() <= 6
                        && !prefix.contains('.')
                        && !suffix.is_empty()
                        && suffix.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
}

fn str_vec(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array).map_or_default(|arr| {
        arr.iter()
            .filter_map(|v| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .collect()
    })
}

fn extract_acceptance_ids(notes: Option<&str>, body: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for source in [notes.unwrap_or(""), body] {
        for tok in source.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
            if tok.starts_with("AC-") && !ids.iter().any(|existing| existing == tok) {
                ids.push(tok.to_owned());
            }
        }
    }
    ids
}

#[path = "workflow_board_cli_history.rs"]
mod history;
pub(crate) use history::{
    attach_execution_evidence, build_historical_approvals, fingerprint, valid_timestamp,
};

pub(crate) fn source_command(raw: &str) -> Option<Vec<String>> {
    task_controls::split_command(raw)
}
