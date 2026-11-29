#![forbid(unsafe_code)]
//! Read-only `.legion-cli/` directory scanner for `previewCliImport` and `applyCliImport`.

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

fn inspect_selected_preparation(
    ws_root: &Path,
    cli_rel: &str,
    spec_id: &str,
    spec_manifest: &mut [WorkflowBoardCliImportSpecManifestEntry],
    digest_parts: &mut Vec<(String, Vec<u8>)>,
) {
    for entry in spec_manifest {
        if entry.spec_id != spec_id {
            entry.preparation_review = None;
        } else if let (Some(review), Some(source)) =
            (&entry.preparation_review, &entry.preparation_path)
        {
            entry.preparation_review_error =
                crate::workflow_board_cli_preparation::inspect_preparation(
                    ws_root,
                    cli_rel,
                    source,
                    review,
                    digest_parts,
                );
        }
        if entry.spec_id == spec_id
            && let Some(review) = &mut entry.preparation_review
        {
            review.planning_decision_preview =
                Some(crate::workflow_board_cli_planning_decisions::inspect(
                    ws_root,
                    cli_rel,
                    spec_id,
                    entry.spec_path.as_deref(),
                    digest_parts,
                ));
        }
    }
}

fn select_cli_spec(
    spec_manifest: &[WorkflowBoardCliImportSpecManifestEntry],
    raw_spec_id: Option<&str>,
    bound_spec_ids: [Option<&str>; 3],
) -> Result<String, WorkflowBoardRequestError> {
    let bound_spec_ids: Vec<_> = bound_spec_ids.into_iter().flatten().collect();
    if let Some(first) = bound_spec_ids.first()
        && bound_spec_ids.iter().any(|spec_id| spec_id != first)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "CLI execution and approval records identify different specifications: {}",
                bound_spec_ids.join(", ")
            ),
        ));
    }
    let explicit_spec_id = raw_spec_id.map(str::trim).filter(|id| !id.is_empty());
    let discovered_ids: Vec<&str> = spec_manifest
        .iter()
        .map(|entry| entry.spec_id.as_str())
        .collect();
    if spec_manifest.len() > 1 && explicit_spec_id.is_none() {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "Multiple CLI specifications require an explicit `specId` selection: {}",
                discovered_ids.join(", ")
            ),
        )
        .with_available_spec_ids(
            discovered_ids
                .iter()
                .map(|spec_id| (*spec_id).to_owned())
                .collect(),
        ));
    }
    let selected_spec_id = explicit_spec_id.or_else(|| bound_spec_ids.first().copied());
    if let Some(selected) = selected_spec_id {
        if !discovered_ids.is_empty() && !discovered_ids.contains(&selected) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                format!(
                    "Selected CLI specification `{selected}` was not discovered; available specifications: {}",
                    discovered_ids.join(", ")
                ),
            ));
        }
        if bound_spec_ids.iter().any(|bound| *bound != selected) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                format!(
                    "Selected CLI specification `{selected}` conflicts with source records bound to {}",
                    bound_spec_ids.join(", ")
                ),
            ));
        }
        Ok(selected.to_owned())
    } else {
        Ok(spec_manifest.first().map_or_else(
            || "legion-cli-project".to_owned(),
            |entry| entry.spec_id.clone(),
        ))
    }
}

fn scan_spec_manifest(
    cli_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<Vec<WorkflowBoardCliImportSpecManifestEntry>, WorkflowBoardRequestError> {
    let specs_root = cli_root.join("specs");
    let workflow_root = cli_root.join("workflow");
    let spec_dirs = discover_spec_ids(&specs_root, &workflow_root, cli_rel)?;

    let mut manifest = Vec::with_capacity(spec_dirs.len());
    for spec_id in spec_dirs {
        let spec_dir = specs_root.join(&spec_id);
        let mut spec_path = None;
        if ensure_real_directory_if_present(&spec_dir, &format!("{cli_rel}/specs/{spec_id}"))? {
            for name in ["SPEC.md", "prd.md"] {
                let path = spec_dir.join(name);
                let relative = format!("{cli_rel}/specs/{spec_id}/{name}");
                if read_manifest_source_file(&path, &relative, digest_parts, 4 * 1024 * 1024)?
                    .is_some()
                {
                    spec_path = Some(relative.clone());
                    preserved.push(relative);
                    break;
                }
            }
        }

        let mut entry = WorkflowBoardCliImportSpecManifestEntry {
            acceptance_receipt: None,
            spec_id,
            spec_path,
            preparation_path: None,
            preparation_digest: None,
            preparation_policy_version: None,
            predecessor_spec_id: None,
            original_input_fingerprint: None,
            preparation_acceptance_mappings: None,
            preparation_review: None,
            preparation_review_error: None,
        };
        read_preparation_record(&mut entry, &workflow_root, cli_rel, digest_parts, preserved)?;
        manifest.push(entry);
    }

    let identity = serde_json::to_vec(
        &manifest
            .iter()
            .map(|entry| {
                (
                    entry.spec_id.as_str(),
                    entry.spec_path.as_deref(),
                    entry.preparation_path.as_deref(),
                    entry.preparation_digest.as_deref(),
                    entry.preparation_policy_version,
                )
            })
            .collect::<Vec<_>>(),
    )
    .map_err(|error| {
        crate::workflow_board_types::internal(format!(
            "Failed to serialize CLI spec manifest: {error}"
        ))
    })?;
    digest_parts.push((format!("{cli_rel}/.import-spec-manifest"), identity));
    Ok(manifest)
}

fn discover_spec_ids(
    specs_root: &Path,
    workflow_root: &Path,
    cli_rel: &str,
) -> Result<BTreeSet<String>, WorkflowBoardRequestError> {
    let mut spec_ids = BTreeSet::new();
    for (root, name) in [(specs_root, "specs"), (workflow_root, "workflow")] {
        let relative = format!("{cli_rel}/{name}");
        if !ensure_real_directory_if_present(root, &relative)? {
            continue;
        }
        let directory_error = |error| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Failed to enumerate CLI specifications under `{relative}`: {error}"),
            )
        };
        for entry in fs::read_dir(root).map_err(directory_error)? {
            let entry = entry.map_err(directory_error)?;
            if !entry.file_type().map_err(directory_error)?.is_dir() {
                continue;
            }
            if name == "workflow" {
                match fs::symlink_metadata(entry.path().join("preparation.yaml")) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(directory_error(error)),
                    Ok(_) => {}
                }
            }
            spec_ids.insert(entry.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(spec_ids)
}

fn read_preparation_record(
    entry: &mut WorkflowBoardCliImportSpecManifestEntry,
    workflow_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<(), WorkflowBoardRequestError> {
    let prep_dir = workflow_root.join(&entry.spec_id);
    let relative = format!("{cli_rel}/workflow/{}/preparation.yaml", entry.spec_id);
    if ensure_real_directory_if_present(&prep_dir, &relative)?
        && let Some(bytes) = read_manifest_source_file(
            &prep_dir.join("preparation.yaml"),
            &relative,
            digest_parts,
            1024 * 1024,
        )?
    {
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|error| format!("Preparation is not UTF-8: {error}"))
            .and_then(|text| parse_yaml_str(text, &relative));
        let value = match parsed {
            Ok(value) => Some(value),
            Err(message) => {
                entry.preparation_review_error = Some(message);
                None
            }
        };
        entry.preparation_policy_version = value
            .as_ref()
            .and_then(|value| value.get("assessment")?.get("policyVersion")?.as_u64())
            .and_then(|version| u32::try_from(version).ok())
            .filter(|version| *version > 0);
        if entry.preparation_policy_version == Some(2) {
            entry.preparation_acceptance_mappings = value
                .as_ref()
                .and_then(|value| read_preparation_mappings(value, &entry.spec_id));
        }
        if let Some(value) = &value {
            match read_preparation_review(value, &entry.spec_id) {
                Ok(review) => {
                    entry
                        .predecessor_spec_id
                        .clone_from(&review.assessment.predecessor_spec_id);
                    entry.original_input_fingerprint =
                        Some(review.assessment.input_fingerprint.clone());
                    entry.preparation_review = Some(review);
                }
                Err(message) => entry.preparation_review_error = Some(message),
            }
        }
        entry.preparation_digest = Some(sha256_prefixed(&bytes));
        entry.preparation_path = Some(relative.clone());
        preserved.push(relative);
    }
    Ok(())
}

fn read_preparation_review(
    value: &Value,
    spec_id: &str,
) -> Result<WorkflowBoardCliImportPreparationReview, String> {
    if value
        .pointer("/assessment/predecessorSpecId")
        .is_some_and(|id| {
            id.as_str()
                .is_none_or(|id| id.is_empty() || id.trim() != id)
        })
    {
        return Err("Preparation predecessor must be an exact nonempty Spec ID".to_owned());
    }
    let mut review: WorkflowBoardCliImportPreparationReview = serde_json::from_value(value.clone())
        .map_err(|error| format!("Preparation source structure could not be read: {error}"))?;
    if review.schema_version != "legion-cli-workflow-preparation/v1"
        || review.assessment.schema_version != "legion-cli-workflow-assessment/v1"
        || review.assessment.policy_version != 2
    {
        return Err("Preparation source format or policy version is unsupported".to_owned());
    }
    if review.assessment.spec_id != spec_id {
        return Err(format!(
            "Preparation belongs to `{}` instead of selected specification `{spec_id}`",
            review.assessment.spec_id
        ));
    }
    review.source_document = value.clone();
    Ok(review)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceAcceptanceMapping {
    criterion_id: String,
    task_ids: Vec<String>,
    methods: Vec<WorkflowBoardCliImportPreparationMethod>,
    not_applicable_when: Option<String>,
}

fn read_preparation_mappings(
    value: &Value,
    spec_id: &str,
) -> Option<Vec<WorkflowBoardCliImportPreparationMapping>> {
    if value.get("schemaVersion")?.as_str()? != "legion-cli-workflow-preparation/v1"
        || value.get("assessment")?.get("specId")?.as_str()? != spec_id
    {
        return None;
    }
    let mappings =
        Vec::<SourceAcceptanceMapping>::deserialize(value.get("acceptanceMappings")?).ok()?;
    let mut criteria = BTreeSet::new();
    let mut summaries = Vec::with_capacity(mappings.len());
    for mapping in mappings {
        if mapping.criterion_id.trim().is_empty()
            || !criteria.insert(mapping.criterion_id.trim().to_owned())
            || mapping.methods.is_empty()
            || mapping.task_ids.iter().any(|id| id.trim().is_empty())
            || mapping
                .not_applicable_when
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
        {
            return None;
        }
        let mut methods = BTreeSet::new();
        if mapping.methods.iter().any(|method| {
            method.id.trim().is_empty()
                || !methods.insert(method.id.trim())
                || method.expected_observation.trim().is_empty()
                || [
                    &method.task_id,
                    &method.command,
                    &method.validator_id,
                    &method.procedure,
                ]
                .into_iter()
                .any(|value| value.as_deref().is_some_and(|text| text.trim().is_empty()))
        }) {
            return None;
        }
        let method_selection = if mapping.methods.len() == 1 {
            WorkflowBoardCliImportMethodSelection::SoleMethod
        } else {
            WorkflowBoardCliImportMethodSelection::ExplicitMethod
        };
        summaries.push(WorkflowBoardCliImportPreparationMapping {
            criterion_id: mapping.criterion_id,
            task_ids: mapping.task_ids,
            not_applicable_when: mapping.not_applicable_when,
            methods: mapping.methods,
            method_selection,
        });
    }
    Some(summaries)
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

fn read_spec_markdown_with_fallback(
    ctx: &mut ScanContext<'_>,
) -> Result<Option<SpecMarkdown>, WorkflowBoardRequestError> {
    let cli_rel = &ctx.cli_rel;
    let spec_id = &ctx.spec_id;
    let spec_primary_path = ctx.cli_root.join("specs").join(spec_id).join("SPEC.md");
    let spec_primary_rel = format!("{cli_rel}/specs/{spec_id}/SPEC.md");
    if let Some((frontmatter, body)) =
        read_markdown_file(&spec_primary_path, &spec_primary_rel, &mut ctx.digest_parts)?
    {
        ctx.preserved.push(spec_primary_rel.clone());
        return Ok(Some(SpecMarkdown {
            source_path: spec_primary_rel,
            frontmatter,
            body,
        }));
    }
    let prd_path = ctx.cli_root.join("specs").join(spec_id).join("prd.md");
    let prd_rel = format!("{cli_rel}/specs/{spec_id}/prd.md");
    Ok(
        read_markdown_file(&prd_path, &prd_rel, &mut ctx.digest_parts)?.map(
            |(frontmatter, body)| {
                ctx.preserved.push(prd_rel.clone());
                SpecMarkdown {
                    source_path: prd_rel,
                    frontmatter,
                    body,
                }
            },
        ),
    )
}

fn read_plan_design_with_fallback(
    ctx: &mut ScanContext<'_>,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let cli_rel = &ctx.cli_rel;
    let spec_id = &ctx.spec_id;
    let design_primary_rel = format!("{cli_rel}/plans/{spec_id}/design.md");
    if let Some((_, body)) = read_markdown_file(
        &ctx.cli_root.join("plans").join(spec_id).join("design.md"),
        &design_primary_rel,
        &mut ctx.digest_parts,
    )? {
        ctx.preserved.push(design_primary_rel);
        return Ok(Some(body));
    }
    let fallback_rel = format!("{cli_rel}/plans/{spec_id}.md");
    if let Some((_, body)) = read_markdown_file(
        &ctx.cli_root.join("plans").join(format!("{spec_id}.md")),
        &fallback_rel,
        &mut ctx.digest_parts,
    )? {
        ctx.preserved.push(fallback_rel);
        return Ok(Some(body));
    }
    Ok(None)
}

fn translate_selected_checks(
    ctx: &mut ScanContext<'_>,
    acceptance_criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    root: &Path,
) {
    for entry in &mut ctx.spec_manifest {
        let preparation_source = entry
            .preparation_path
            .as_deref()
            .zip(entry.preparation_digest.as_deref());
        if entry.spec_id == ctx.spec_id
            && let Some(review) = &mut entry.preparation_review
        {
            review.comparison_preview = crate::workflow_board_cli_comparisons::inspect(
                root,
                &ctx.cli_rel,
                review,
                &mut ctx.digest_parts,
            );
            review.testing_method_preview =
                crate::workflow_board_cli_testing::inspect(review, tasks);
            review.strategy_preview = crate::workflow_board_cli_strategy::inspect(
                root,
                review,
                acceptance_criteria,
                tasks,
                &mut ctx.digest_parts,
            );
            crate::workflow_board_cli_check_translation::translate(
                review,
                entry.preparation_acceptance_mappings.as_deref(),
                acceptance_criteria,
                tasks,
                ctx.plan_apr_val.as_ref(),
                preparation_source,
            );
            review.native_preparation_proposal = preparation_source.map(|source| {
                native_preparation::propose(review, acceptance_criteria, source, &ctx.digest_parts)
            });
        }
    }
}

fn scan_spec_content(
    ctx: &mut ScanContext<'_>,
) -> Result<ScannedSpecContent, WorkflowBoardRequestError> {
    let spec_file = read_spec_markdown_with_fallback(ctx)?;
    inspect_acceptance_receipt(ctx)?;
    let spec_id = &ctx.spec_id;
    extract_spec_content(
        spec_id,
        spec_file
            .as_ref()
            .map_or(spec_id.as_str(), |spec| spec.source_path.as_str()),
        spec_file
            .as_ref()
            .and_then(|spec| spec.frontmatter.as_ref()),
        spec_file.as_ref().map(|spec| spec.body.as_str()),
    )
}

fn finish_scan_cli_project<T>(
    mut ctx: ScanContext<'_>,
    observe: impl FnOnce(&[(String, Vec<u8>)]) -> T,
) -> Result<(ScannedCliProject, T), WorkflowBoardRequestError> {
    let ScannedSpecContent {
        title,
        brief,
        acceptance_criteria,
        constraints,
        source_spec,
    } = scan_spec_content(&mut ctx)?;
    let cli_rel = &ctx.cli_rel;

    let (decisions, assumption_ids, mut dec_paths) =
        scan_decisions_and_assumptions(ctx.cli_root, cli_rel, &mut ctx.digest_parts)?;
    ctx.preserved.append(&mut dec_paths);

    let (mut tasks, mut task_paths) = scan_tasks(
        ctx.cli_root,
        cli_rel,
        &ctx.execution_state,
        ctx.exec_missing_note.as_ref(),
        &mut ctx.digest_parts,
    )?;
    ctx.preserved.append(&mut task_paths);
    ctx.warnings
        .extend(crate::workflow_board_cli_task_scope::contract_warnings(
            &tasks,
        ));

    let acceptance_criterion_ids = extract_ac_ids(ctx.plan_apr_val.as_ref(), &acceptance_criteria);
    crate::workflow_board_cli_task_scope::attribute_legacy(&mut tasks, &ctx.spec_manifest);
    let ws_root = ctx.ws_root;
    translate_selected_checks(&mut ctx, &acceptance_criteria, &tasks, ws_root);
    let (mut tasks, task_scope_refusals) =
        crate::workflow_board_cli_task_scope::select(tasks, &ctx.spec_id, &ctx.spec_manifest);
    ctx.warnings.extend(task_scope_refusals.iter().cloned());
    let missing_log_notes = collect_missing_log_notes(&mut tasks, ctx.exec_missing_note.take());

    let (approvals, mut historical_receipts) = build_historical_approvals(
        &ctx.spec_apr_rel,
        ctx.spec_apr_val.as_ref(),
        &ctx.plan_apr_rel,
        ctx.plan_apr_val.as_ref(),
    );
    if let Some(er) = ctx.exec_receipt.take() {
        historical_receipts.push(er);
    }

    let plan_design_markdown = read_plan_design_with_fallback(&mut ctx)?;
    let plan_review_markdown = read_plan_review(&mut ctx, &mut historical_receipts)?;
    let (stage, status) = derive_stage_and_status(&ctx, &tasks, plan_design_markdown.as_deref());
    let assistance_history = capture_assistance(&mut ctx);
    let cli_rel = &ctx.cli_rel;
    let source_digest = compute_source_digest(&mut ctx.digest_parts)?;
    let source_input_manifest = source_input_manifest(&ctx.digest_parts, cli_rel, &source_digest);
    let captured = observe(&ctx.digest_parts);
    let cfg_rel = format!("{cli_rel}/config.yaml");
    let mut source_refs = Vec::new();
    if ctx.preserved.iter().any(|p| p == &cfg_rel) {
        source_refs.push(cfg_rel);
    }
    Ok((
        ScannedCliProject {
            assistance_history,
            task_scope_refusals,
            adoption: None,
            source_cli_dir: ctx.cli_rel,
            source_digest,
            source_input_manifest,
            spec_id: ctx.spec_id,
            source_spec,
            source_plan_approval: ctx.plan_apr_val.clone(),
            spec_manifest: ctx.spec_manifest,
            title,
            brief,
            stage,
            status,
            acceptance_criteria,
            constraints,
            source_refs,
            decisions,
            assumption_ids,
            acceptance_criterion_ids,
            tasks,
            approvals,
            historical_receipts,
            unsupported_policies: ctx.unsupported_policies,
            assurance_policy_summary: ctx.assurance_policy_summary,
            assurance_policy_json: ctx.assurance_policy_json,
            missing_log_notes,
            active_locks: ctx.active_locks,
            stale_locks: ctx.stale_locks,
            preserved_artifact_paths: ctx.preserved,
            execution_state: ctx.execution_state,
            plan_design_markdown,
            plan_review_markdown,
            warnings: ctx.warnings,
        },
        captured,
    ))
}

fn read_plan_review(
    ctx: &mut ScanContext<'_>,
    receipts: &mut Vec<WorkflowBoardCliImportHistoricalReceipt>,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let spec = &ctx.spec_id;
    let relative_path = format!("{}/plans/{spec}/review.md", ctx.cli_rel);
    let review = read_markdown_file(
        &ctx.cli_root.join("plans").join(spec).join("review.md"),
        &relative_path,
        &mut ctx.digest_parts,
    )?
    .map(|(_, content)| content);
    if review.is_some() {
        receipts.push(WorkflowBoardCliImportHistoricalReceipt {
            execution_evidence: None,
            id: "hist-review-1".to_owned(),
            kind: WorkflowBoardCliImportHistoricalReceiptKind::Review,
            status: WorkflowBoardCliImportHistoricalStatus::Historical,
            source_path: relative_path,
            recorded_at: None,
            recorded_by: None,
            summary: "Historical plan/task review note imported from .legion-cli".to_owned(),
            requires_native_revalidation: true,
        });
    }
    Ok(review)
}

fn inspect_acceptance_receipt(ctx: &mut ScanContext<'_>) -> Result<(), WorkflowBoardRequestError> {
    let workflow = ctx.cli_root.join("workflow");
    if !ensure_real_directory_if_present(&workflow, &format!("{}/workflow", ctx.cli_rel))? {
        return Ok(());
    }
    let path = format!("{}/workflow/acceptance.yaml", ctx.cli_rel);
    let Some(bytes) = read_manifest_source_file(
        &workflow.join("acceptance.yaml"),
        &path,
        &mut ctx.digest_parts,
        512 * 1024,
    )?
    else {
        return Ok(());
    };
    let text = std::str::from_utf8(&bytes).map_err(|error| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Invalid acceptance receipt UTF-8: {error}"),
        )
    })?;
    let value = crate::workflow_board_cli_yaml::parse_yaml_str(text, &path).map_err(|error| {
        WorkflowBoardRequestError::new(WorkflowBoardRequestErrorCode::InvalidInput, error)
    })?;
    if let Some(entry) = ctx
        .spec_manifest
        .iter_mut()
        .find(|entry| entry.spec_id == ctx.spec_id)
    {
        entry.acceptance_receipt = Some(crate::workflow_board_cli_acceptance::inspect(
            value,
            &path,
            sha256_prefixed(&bytes),
            &ctx.spec_id,
            entry.preparation_acceptance_mappings.as_deref(),
            ctx.plan_apr_val.as_ref(),
        ));
    }
    ctx.preserved.push(path);
    Ok(())
}

fn collect_missing_log_notes(
    tasks: &mut [ScannedTask],
    mut exec_missing_note: Option<WorkflowBoardCliImportMissingLogNote>,
) -> Vec<WorkflowBoardCliImportMissingLogNote> {
    if let Some(ref mut note) = exec_missing_note
        && let Some(blocked_task) = tasks
            .iter()
            .find(|t| t.status == WorkflowBoardTaskStatus::Blocked)
    {
        note.task_id = Some(blocked_task.id.clone());
    }
    let mut missing_log_notes = Vec::new();
    for t in tasks {
        if t.status == WorkflowBoardTaskStatus::Blocked
            && let Some(ref note) = exec_missing_note
            && t.missing_log_notes.is_empty()
        {
            t.missing_log_notes.push(note.clone());
        }
        missing_log_notes.extend(t.missing_log_notes.iter().cloned());
    }
    if missing_log_notes.is_empty()
        && let Some(note) = exec_missing_note
    {
        missing_log_notes.push(note);
    }
    missing_log_notes
}

fn derive_stage_and_status(
    ctx: &ScanContext<'_>,
    tasks: &[ScannedTask],
    plan_design_markdown: Option<&str>,
) -> (WorkflowBoardStage, WorkflowBoardCardStatus) {
    let stage = if ctx.plan_apr_val.is_some() || ctx.execution_state.status.is_some() {
        WorkflowBoardStage::Execute
    } else if !tasks.is_empty() || plan_design_markdown.is_some() {
        WorkflowBoardStage::Plan
    } else {
        WorkflowBoardStage::Spec
    };
    let has_blocked_task = tasks.iter().any(|t| {
        matches!(
            t.status,
            WorkflowBoardTaskStatus::Blocked | WorkflowBoardTaskStatus::Failed
        )
    });
    let status = if has_blocked_task || ctx.execution_state.status.as_deref() == Some("blocked") {
        WorkflowBoardCardStatus::Blocked
    } else {
        WorkflowBoardCardStatus::Active
    };
    (stage, status)
}

fn compute_source_digest(
    digest_parts: &mut [(String, Vec<u8>)],
) -> Result<String, WorkflowBoardRequestError> {
    digest_parts.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(pair) = digest_parts
        .windows(2)
        .find(|pair| pair[0].0 == pair[1].0 && pair[0].1 != pair[1].1)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "CLI source `{}` changed during capture. Preview the source again.",
                pair[0].0
            ),
        ));
    }
    Ok(captured_source_digest(digest_parts, None))
}

pub(crate) fn captured_source_digest(
    parts: &[(String, Vec<u8>)],
    replacement: Option<(&str, &[u8])>,
) -> String {
    let mut digest = Sha256::new();
    for (path, bytes) in parts {
        digest.update(path.as_bytes());
        digest.update([0]);
        digest.update(
            replacement
                .filter(|(selected, _)| *selected == path)
                .map_or(bytes.as_slice(), |(_, value)| value),
        );
        digest.update([0xff]);
    }
    format!("sha256:{:x}", digest.finalize())
}

fn source_input_manifest(
    sorted_parts: &[(String, Vec<u8>)],
    cli_rel: &str,
    source_digest: &str,
) -> WorkflowBoardCliSourceInputManifest {
    const MAX_FILES: usize = 128;
    const MAX_SERIALIZED_BYTES: usize = 32 * 1024;

    let synthetic_spec_manifest = format!("{cli_rel}/.import-spec-manifest");
    let mut files = Vec::new();
    let mut file_count = 0;
    let mut remaining_bytes = MAX_SERIALIZED_BYTES - 256;
    let mut last_path = None;
    for (path, bytes) in sorted_parts {
        if last_path == Some(path.as_str()) {
            continue;
        }
        last_path = Some(path.as_str());
        if path == &synthetic_spec_manifest || path.starts_with("preparation-observation:") {
            continue;
        }
        file_count += 1;
        if files.len() == MAX_FILES || path.trim() != path || !is_valid_non_git_artifact_key(path) {
            continue;
        }
        let input = WorkflowBoardCliSourceInput {
            path: path.clone(),
            digest: sha256_prefixed(bytes),
        };
        let Ok(serialized) = serde_json::to_vec(&input) else {
            continue;
        };
        if let Some(remaining) = remaining_bytes.checked_sub(serialized.len() + 1) {
            remaining_bytes = remaining;
            files.push(input);
        }
    }
    WorkflowBoardCliSourceInputManifest {
        capture_version: SOURCE_CAPTURE_VERSION,
        source_digest: source_digest.to_owned(),
        file_count,
        omitted_file_count: file_count - files.len(),
        files,
    }
}

#[cfg(test)]
mod source_capture_tests {
    use super::*;

    #[test]
    fn repeated_cli_source_captures_must_agree() -> Result<(), WorkflowBoardRequestError> {
        let path = ".legion-cli/specs/request/SPEC.md".to_owned();
        let mut consistent = [
            (path.clone(), b"approved source".to_vec()),
            (".legion-cli/config.yaml".into(), b"config".to_vec()),
            (path.clone(), b"approved source".to_vec()),
        ];
        let first = compute_source_digest(&mut consistent)?;
        assert_eq!(first, sha256_prefixed(b".legion-cli/config.yaml\0config\xff.legion-cli/specs/request/SPEC.md\0approved source\xff.legion-cli/specs/request/SPEC.md\0approved source\xff"));
        consistent.reverse();
        assert_eq!(compute_source_digest(&mut consistent)?, first);

        let mut different = [
            (path.clone(), b"approved source".to_vec()),
            (".legion-cli/config.yaml".into(), b"config".to_vec()),
            (path.clone(), b"concurrent edit".to_vec()),
        ];
        let conflict = compute_source_digest(&mut different)
            .expect_err("the same path cannot bind conflicting captured bytes");
        assert_eq!(
            conflict.code,
            WorkflowBoardRequestErrorCode::ContractConflict
        );
        assert!(conflict.message.contains(&path));
        Ok(())
    }
}

fn extract_ac_ids(
    plan_apr_val: Option<&Value>,
    acceptance_criteria: &[WorkflowBoardAcceptanceCriterion],
) -> Vec<String> {
    let mut ids: Vec<String> = plan_apr_val
        .and_then(|v| v.get("acceptanceIds"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        });
    if ids.is_empty() {
        ids = acceptance_criteria.iter().map(|c| c.id.clone()).collect();
    }
    ids
}

fn capture_assistance(
    ctx: &mut ScanContext<'_>,
) -> Option<legion_contracts::workflow_board::WorkflowBoardCliAssistanceHistory> {
    let known = ctx
        .spec_manifest
        .iter()
        .map(|entry| entry.spec_id.clone())
        .collect::<Vec<_>>();
    let history = crate::workflow_board_cli_assistance::capture(
        ctx.ws_root,
        &ctx.cli_rel,
        &ctx.spec_id,
        &known,
        &mut ctx.digest_parts,
    );
    if let Some(history) = &history {
        ctx.preserved.extend(
            history
                .records
                .iter()
                .filter(|record| record.source_digest.is_some())
                .map(|record| record.source_path.clone()),
        );
    }
    history
}

fn scan_execution_source(
    ws_root: &Path,
    cli_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<
    (
        ScannedExecutionState,
        Option<WorkflowBoardCliImportMissingLogNote>,
        Option<WorkflowBoardCliImportHistoricalReceipt>,
    ),
    WorkflowBoardRequestError,
> {
    let rel = format!("{cli_rel}/workflow/execution.yaml");
    let value = read_yaml_file(
        &cli_root.join("workflow/execution.yaml"),
        &rel,
        digest_parts,
    )?;
    if value.is_some() {
        preserved.push(rel.clone());
    }
    let (state, note, mut receipt) = parse_execution_state(ws_root, cli_rel, value.as_ref());
    attach_execution_evidence(ws_root, &rel, value.as_ref(), digest_parts, &mut receipt);
    Ok((state, note, receipt))
}
