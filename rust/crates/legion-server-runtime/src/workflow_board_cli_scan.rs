#![forbid(unsafe_code)]
//! Read-only `.legion-cli/` directory scanner for `previewCliImport` and `applyCliImport`.

#[path = "workflow_board_cli_scan_preparation.rs"]
mod preparation;
use preparation::{inspect_selected_preparation, scan_spec_manifest, select_cli_spec};
#[path = "workflow_board_cli_scan_evidence.rs"]
mod evidence;
pub(crate) use evidence::captured_source_digest;
#[cfg(test)]
use evidence::compute_source_digest;
use evidence::{finish_scan_cli_project, scan_execution_source};

use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCardStatus,
    WorkflowBoardCliImportHistoricalReceipt, WorkflowBoardCliImportHistoricalReceiptKind,
    WorkflowBoardCliImportHistoricalStatus, WorkflowBoardCliImportLockEntry,
    WorkflowBoardCliImportMethodSelection, WorkflowBoardCliImportMissingLogNote,
    WorkflowBoardCliImportPreparationMapping, WorkflowBoardCliImportPreparationMethod,
    WorkflowBoardCliImportPreparationReview, WorkflowBoardCliImportSpecManifestEntry,
    WorkflowBoardCliImportUnsupportedPolicy, WorkflowBoardCliSourceInput,
    WorkflowBoardCliSourceInputManifest, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    WorkflowBoardStage, WorkflowBoardTaskStatus, WorkflowBoardTaskTestingMethod,
    is_valid_input_path, is_valid_non_git_artifact_key,
};
use legion_workflows::sha256_prefixed;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::workflow_board_cli_locks::{CliSourceClaim, scan_cli_locks};
use crate::workflow_board_cli_scan_meta::{
    ScannedDecision, ScannedExecutionState, parse_execution_state, read_markdown_file,
    read_yaml_file, scan_decisions_and_assumptions,
};
use crate::workflow_board_cli_scan_tasks::{
    ScannedSpecContent, attach_execution_evidence, build_historical_approvals,
    extract_spec_content, scan_tasks, str_field,
};
use crate::workflow_board_cli_yaml::parse_yaml_str;
use crate::workflow_board_fs::is_symlink_or_reparse_point;

pub(crate) const SOURCE_CAPTURE_VERSION: u8 = 1;
#[path = "workflow_board_cli_native_preparation.rs"]
mod native_preparation;

#[derive(Debug, Clone)]
pub(crate) struct ScannedTask {
    pub source_document: Value,
    pub source_path: String,
    pub contract_refusal: Option<String>,
    pub source_spec_id: Option<String>,
    pub source_verification_commands: Vec<String>,
    pub id: String,
    pub title: String,
    pub status: WorkflowBoardTaskStatus,
    pub priority: String,
    pub parent_id: Option<String>,
    pub blocked_by: Vec<String>,
    pub blocks: Vec<String>,
    pub files_allowed: Vec<String>,
    pub files_forbidden: Option<Vec<String>>,
    pub expected_artifacts: Vec<String>,
    pub verification_commands: Vec<Vec<String>>,
    pub verification_commands_present: bool,
    pub testing_method: WorkflowBoardTaskTestingMethod,
    pub acceptance_ids: Vec<String>,
    pub blocker_summary: Option<String>,
    pub notes: Option<String>,
    pub max_files_touched: Option<i64>,
    pub missing_log_notes: Vec<WorkflowBoardCliImportMissingLogNote>,
}

#[derive(Debug, Clone)]
pub(crate) struct ScannedApproval {
    pub id: String,
    pub gate: String,
    pub artifact_digest: String,
    pub spec_digest: Option<String>,
    pub plan_digest: Option<String>,
    pub tasks_digest: Option<String>,
    pub approved_by: String,
    pub approved_at: String,
    pub metadata_json: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ScannedCliProject {
    pub assistance_history:
        Option<legion_contracts::workflow_board::WorkflowBoardCliAssistanceHistory>,
    pub task_scope_refusals: Vec<String>,
    pub adoption: Option<legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft>,
    pub source_cli_dir: String,
    pub source_digest: String,
    pub source_input_manifest: WorkflowBoardCliSourceInputManifest,
    pub spec_id: String,
    pub source_spec: serde_json::Value,
    pub source_plan_approval: Option<serde_json::Value>,
    pub spec_manifest: Vec<WorkflowBoardCliImportSpecManifestEntry>,
    pub title: String,
    pub brief: String,
    pub stage: WorkflowBoardStage,
    pub status: WorkflowBoardCardStatus,
    pub acceptance_criteria: Vec<WorkflowBoardAcceptanceCriterion>,
    pub constraints: Vec<String>,
    pub source_refs: Vec<String>,
    pub decisions: Vec<ScannedDecision>,
    pub assumption_ids: Vec<String>,
    pub acceptance_criterion_ids: Vec<String>,
    pub tasks: Vec<ScannedTask>,
    pub approvals: Vec<ScannedApproval>,
    pub historical_receipts: Vec<WorkflowBoardCliImportHistoricalReceipt>,
    pub unsupported_policies: Vec<WorkflowBoardCliImportUnsupportedPolicy>,
    pub assurance_policy_summary: Option<String>,
    pub assurance_policy_json: Option<String>,
    pub missing_log_notes: Vec<WorkflowBoardCliImportMissingLogNote>,
    pub active_locks: Vec<WorkflowBoardCliImportLockEntry>,
    pub stale_locks: Vec<WorkflowBoardCliImportLockEntry>,
    pub preserved_artifact_paths: Vec<String>,
    pub execution_state: ScannedExecutionState,
    pub plan_design_markdown: Option<String>,
    pub plan_review_markdown: Option<String>,
    pub warnings: Vec<String>,
}

pub(crate) fn scan_cli_project(
    ws_root: &Path,
    raw_cli_dir: Option<&str>,
    raw_spec_id: Option<&str>,
    claim: Option<&CliSourceClaim>,
) -> Result<ScannedCliProject, WorkflowBoardRequestError> {
    scan_cli_project_with_capture(ws_root, raw_cli_dir, raw_spec_id, claim, |_| ())
        .map(|(scan, ())| scan)
}

pub(crate) fn scan_cli_project_with_capture<T>(
    ws_root: &Path,
    raw_cli_dir: Option<&str>,
    raw_spec_id: Option<&str>,
    claim: Option<&CliSourceClaim>,
    observe: impl FnOnce(&[(String, Vec<u8>)]) -> T,
) -> Result<(ScannedCliProject, T), WorkflowBoardRequestError> {
    let (cli_rel, cli_root) = resolve_cli_root(ws_root, raw_cli_dir)?;
    let (active_locks, stale_locks) = scan_cli_locks(&cli_root, &cli_rel, claim)?;
    let mut digest_parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut preserved = Vec::new();
    let mut warnings = Vec::new();
    let mut spec_manifest =
        scan_spec_manifest(&cli_root, &cli_rel, &mut digest_parts, &mut preserved)?;
    if !stale_locks.is_empty() {
        warnings.push(format!(
            "Detected {} stale dead-PID lock(s)",
            stale_locks.len()
        ));
    }

    let config_val = read_yaml_file(
        &cli_root.join("config.yaml"),
        &format!("{cli_rel}/config.yaml"),
        &mut digest_parts,
    )?;
    if config_val.is_some() {
        preserved.push(format!("{cli_rel}/config.yaml"));
    }
    let (unsupported_policies, assurance_policy_summary, assurance_policy_json) =
        crate::workflow_board_cli_scan_meta::scan_policies(
            &cli_root,
            &cli_rel,
            config_val.as_ref(),
            &mut digest_parts,
        )?;

    let (execution_state, exec_missing_note, exec_receipt) = scan_execution_source(
        ws_root,
        &cli_root,
        &cli_rel,
        &mut digest_parts,
        &mut preserved,
    )?;

    let spec_apr_rel = format!("{cli_rel}/workflow/spec-approval.yaml");
    let spec_apr_val = read_yaml_file(
        &cli_root.join("workflow").join("spec-approval.yaml"),
        &spec_apr_rel,
        &mut digest_parts,
    )?;
    if spec_apr_val.is_some() {
        preserved.push(spec_apr_rel.clone());
    }

    let plan_apr_rel = format!("{cli_rel}/workflow/plan-approval.yaml");
    let plan_apr_val = read_yaml_file(
        &cli_root.join("workflow").join("plan-approval.yaml"),
        &plan_apr_rel,
        &mut digest_parts,
    )?;
    if plan_apr_val.is_some() {
        preserved.push(plan_apr_rel.clone());
    }

    let plan_approval_spec_id = str_field(plan_apr_val.as_ref(), "specId");
    let spec_approval_spec_id = str_field(spec_apr_val.as_ref(), "specId");
    let bound_spec_ids = [
        execution_state.spec_id.as_deref(),
        plan_approval_spec_id.as_deref(),
        spec_approval_spec_id.as_deref(),
    ];
    let spec_id = select_cli_spec(&spec_manifest, raw_spec_id, bound_spec_ids)?;
    inspect_selected_preparation(
        ws_root,
        &cli_rel,
        &spec_id,
        &mut spec_manifest,
        &mut digest_parts,
    );

    finish_scan_cli_project(
        ScanContext {
            ws_root,
            cli_root: &cli_root,
            cli_rel,
            spec_id,
            spec_manifest,
            execution_state,
            exec_missing_note,
            exec_receipt,
            spec_apr_rel,
            spec_apr_val,
            plan_apr_rel,
            plan_apr_val,
            unsupported_policies,
            assurance_policy_summary,
            assurance_policy_json,
            active_locks,
            stale_locks,
            preserved,
            warnings,
            digest_parts,
        },
        observe,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceAcceptanceMapping {
    criterion_id: String,
    task_ids: Vec<String>,
    methods: Vec<WorkflowBoardCliImportPreparationMethod>,
    not_applicable_when: Option<String>,
}

fn ensure_real_directory_if_present(
    path: &Path,
    relative: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if is_symlink_or_reparse_point(&metadata) || !metadata.is_dir() => {
            Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("CLI source directory `{relative}` must be a regular directory"),
            ))
        }
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Failed to inspect `{relative}`: {error}"),
        )),
    }
}

fn read_manifest_source_file(
    path: &Path,
    relative: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, WorkflowBoardRequestError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Failed to inspect `{relative}`: {error}"),
            ));
        }
    };
    if is_symlink_or_reparse_point(&metadata) || !metadata.is_file() {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("CLI source file `{relative}` must be a regular file"),
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(max_bytes + 1).read_to_end(&mut bytes))
        .map_err(|error| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Failed to read `{relative}`: {error}"),
            )
        })?;
    if bytes.len() as u64 > max_bytes {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("CLI source file `{relative}` exceeds its {max_bytes}-byte inspection limit"),
        ));
    }
    digest_parts.push((relative.to_owned(), bytes.clone()));
    Ok(Some(bytes))
}

pub(crate) fn resolve_cli_root(
    ws_root: &Path,
    raw_cli_dir: Option<&str>,
) -> Result<(String, std::path::PathBuf), WorkflowBoardRequestError> {
    let cli_rel = raw_cli_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".legion-cli")
        .replace('\\', "/");
    if !is_valid_input_path(&cli_rel) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Invalid cliDir path `{cli_rel}`"),
        ));
    }
    let mut cli_root = ws_root.to_path_buf();
    for segment in cli_rel.split('/') {
        cli_root.push(segment);
        let meta = fs::symlink_metadata(&cli_root).map_err(|_| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ArtifactNotFound,
                format!("CLI project directory `{cli_rel}` was not found (missing or absent under workspace root)"),
            )
        })?;
        if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("CLI project path `{cli_rel}` is not a valid directory"),
            ));
        }
    }
    Ok((cli_rel, cli_root))
}

struct ScanContext<'a> {
    ws_root: &'a Path,
    cli_root: &'a Path,
    cli_rel: String,
    spec_id: String,
    spec_manifest: Vec<WorkflowBoardCliImportSpecManifestEntry>,
    execution_state: ScannedExecutionState,
    exec_missing_note: Option<WorkflowBoardCliImportMissingLogNote>,
    exec_receipt: Option<WorkflowBoardCliImportHistoricalReceipt>,
    spec_apr_rel: String,
    spec_apr_val: Option<Value>,
    plan_apr_rel: String,
    plan_apr_val: Option<Value>,
    unsupported_policies: Vec<WorkflowBoardCliImportUnsupportedPolicy>,
    assurance_policy_summary: Option<String>,
    assurance_policy_json: Option<String>,
    active_locks: Vec<WorkflowBoardCliImportLockEntry>,
    stale_locks: Vec<WorkflowBoardCliImportLockEntry>,
    preserved: Vec<String>,
    warnings: Vec<String>,
    digest_parts: Vec<(String, Vec<u8>)>,
}

struct SpecMarkdown {
    source_path: String,
    frontmatter: Option<Value>,
    body: String,
}

#[cfg(test)]
#[path = "workflow_board_cli_scan/source_capture_tests.rs"]
mod source_capture_tests;
