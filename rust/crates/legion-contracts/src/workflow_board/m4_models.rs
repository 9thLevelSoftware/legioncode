//! M4 `.legion-cli` import models, lock entries, unsupported policy descriptors, and provenance.

use serde::{Deserialize, Deserializer, Serialize, de};

use super::m2_task_models::WorkflowBoardTaskStatus;
use super::m2_validators::is_valid_argv_command;
use super::validators::{
    deserialize_artifact_key, deserialize_artifact_key_vec, deserialize_opt_artifact_key,
    deserialize_opt_positive_revision, deserialize_opt_trimmed_non_empty,
    deserialize_trimmed_non_empty, deserialize_trimmed_non_empty_vec,
};

/// Constraint a CLI import adds when the source declares no `mustNotChange` entries.
pub const CLI_IMPORT_DEFAULT_CONSTRAINT: &str =
    "Preserve CLI import provenance and do not auto-commit";

fn deserialize_argv_command_vec<'de, D>(deserializer: D) -> Result<Vec<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let cmds = Vec::<Vec<String>>::deserialize(deserializer)?;
    cmds.into_iter()
        .map(|argv| {
            let trimmed: Vec<String> = argv.into_iter().map(|s| s.trim().to_owned()).collect();
            if is_valid_argv_command(&trimmed) {
                Ok(trimmed)
            } else {
                Err(de::Error::custom(
                    "expected a valid argv-only command without shell wrappers or control operators",
                ))
            }
        })
        .collect()
}

/// Lock source kind detected under `.legion-cli/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportLockKind {
    /// `.legion-cli/index/engine.lock` (+ `.steal`).
    EngineLock,
    /// `.legion-cli/cache/live-spawn/*.json` or `live-spawn.json`.
    LiveSpawn,
    /// `.legion-cli/cache/runs/<runId>/resume.json`.
    ResumeJson,
}

/// Lock liveness classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportLockStatus {
    /// Active CLI run or uncertain termination — refuses takeover.
    Active,
    /// Dead-PID stale lock — surfaced as informational warning only.
    Stale,
}

/// Detected CLI lock entry during `.legion-cli/` scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportLockEntry {
    /// Lock file kind.
    pub kind: WorkflowBoardCliImportLockKind,
    /// Relative workspace path to the lock file.
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub relative_path: String,
    /// Active or stale status.
    pub status: WorkflowBoardCliImportLockStatus,
    /// OS process ID if recorded.
    #[serde(deserialize_with = "deserialize_opt_positive_revision")]
    pub pid: Option<u64>,
    /// Run identifier if recorded.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub run_id: Option<String>,
    /// Start/acquired timestamp if recorded.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub started_at: Option<String>,
    /// Human-readable explanation.
    pub message: String,
}

/// Policy acknowledgement state for an imported unsupported CLI policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportPolicyStatus {
    /// Not yet acknowledged by operator; blocks Execute.
    Unsupported,
    /// Explicitly acknowledged by operator.
    Acknowledged,
}

/// Adopted CLI policy not natively enforced by `LegionCode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportUnsupportedPolicy {
    /// Policy key (e.g. `sandbox.requireHardened`, `qa.passScore`, `skills.trustKeys`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub key: String,
    /// Policy category (`sandbox`, `qa`, `skills`, `mcp`, `dashboard`, `assurance`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub category: String,
    /// Human-readable description of the policy and native difference.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub summary: String,
    /// Configured value from `.legion-cli` serialized concisely.
    pub configured_value: Option<String>,
    /// Acknowledgement status.
    pub status: WorkflowBoardCliImportPolicyStatus,
    /// Blocking policy; acknowledgement cannot supply a required unavailable enforcement control.
    pub blocks_execution: bool,
    /// Relative path where the policy was declared.
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub source_path: String,
}

/// Kind of historical CLI evidence receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportHistoricalReceiptKind {
    /// `workflow/spec-approval.yaml`.
    SpecApproval,
    /// `workflow/plan-approval.yaml`.
    PlanApproval,
    /// `workflow/execution.yaml`.
    Execution,
    /// `plans/*/review.md` or execution review summary.
    Review,
    /// Imported verification check / failure outcome.
    Check,
}

/// Fixed `"historical"` status tag for CLI receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportHistoricalStatus {
    /// Imported historical evidence awaiting native revalidation.
    Historical,
}

/// Historical CLI approval/execution/check receipt surfaced on preview and card detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportHistoricalReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_evidence: Option<super::WorkflowBoardCliHistoricalExecutionEvidence>,
    /// Deterministic receipt identifier.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub id: String,
    /// Receipt classification.
    pub kind: WorkflowBoardCliImportHistoricalReceiptKind,
    /// Always `"historical"`.
    pub status: WorkflowBoardCliImportHistoricalStatus,
    /// Relative source file path under `.legion-cli/`.
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub source_path: String,
    /// Timestamp recorded in the CLI file, if any.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub recorded_at: Option<String>,
    /// Principal/actor recorded in the CLI file, if any.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub recorded_by: Option<String>,
    /// Human-readable summary of the historical receipt.
    pub summary: String,
    /// Always `true` until natively revalidated.
    pub requires_native_revalidation: bool,
}

/// Explicit note for a gitignored `.legion-cli/cache/**` log file that is absent on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportMissingLogNote {
    /// Related task ID (`TSK-*`), if known.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub task_id: Option<String>,
    /// Related check ID, if known.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub check_id: Option<String>,
    /// Relative path to the missing log file.
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub relative_path: String,
    /// Failed or referenced command string, if recorded.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub command: Option<String>,
    /// Explanatory note surfaced to the user.
    pub note: String,
}

/// Preview summary for an imported CLI task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportTaskPreview {
    /// Preserved task ID alias (`TSK-*`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub id: String,
    /// Preserved task ID (`TSK-*`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub task_id: String,
    /// Task title.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub title: String,
    /// Preserved task status (`todo`, `blocked`, `completed`, etc.).
    pub status: WorkflowBoardTaskStatus,
    /// Explicit blocker summary if blocked/failed.
    pub blocker_summary: Option<String>,
    /// Argv-only verification commands from task contract.
    #[serde(deserialize_with = "deserialize_argv_command_vec")]
    pub verification_commands: Vec<Vec<String>>,
    /// Missing cache log notes associated with this task.
    pub missing_log_notes: Vec<WorkflowBoardCliImportMissingLogNote>,
}

/// How the CLI chooses one prepared acceptance method for a criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportMethodSelection {
    /// The one prepared method may be inferred when no ID is supplied.
    SoleMethod,
    /// The caller must supply an exact prepared method ID.
    ExplicitMethod,
}

/// Source method categories from policy-2 workflow preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportPreparationMethodKind {
    /// Verification command from a responsible task.
    TaskCheck,
    /// Planned integration check.
    IntegrationCheck,
    /// Adopted assurance validator.
    Assurance,
    /// Manual evidence procedure.
    Manual,
    /// External evidence procedure.
    External,
}

/// One prepared acceptance method. Command text is historical preview data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliImportPreparationMethod {
    /// Exact source method ID.
    pub id: String,
    /// Source method category.
    pub kind: WorkflowBoardCliImportPreparationMethodKind,
    /// Observation requested by the source preparation.
    pub expected_observation: String,
    /// Responsible task for a task check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Historical source command text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Source assurance validator ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validator_id: Option<String>,
    /// Source manual or external evidence procedure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub procedure: Option<String>,
}

/// Prepared acceptance methods for an exact source criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportPreparationMapping {
    /// Source criterion ID.
    pub criterion_id: String,
    /// Source responsible task IDs.
    pub task_ids: Vec<String>,
    /// Source non-applicability condition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable_when: Option<String>,
    /// Exact methods in source order.
    pub methods: Vec<WorkflowBoardCliImportPreparationMethod>,
    /// Selection semantics from the source policy.
    pub method_selection: WorkflowBoardCliImportMethodSelection,
}

/// One source applicability assessment, retained without deriving native readiness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportPreparationStage {
    /// Exact source preparation area.
    pub stage: String,
    /// Required or not-applicable disposition from the source.
    pub decision: String,
    /// Original applicability rationale.
    pub rationale: String,
    /// Original evidence references, including labeled assumptions.
    pub evidence_refs: Vec<String>,
}

/// Source assessment preserved without promoting its readiness claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportPreparationAssessment {
    /// Exact source assessment format.
    pub schema_version: String,
    /// Source policy version.
    pub policy_version: u32,
    /// Assessed specification identity.
    pub spec_id: String,
    /// Original CLI input fingerprint, independent of the native source digest.
    pub input_fingerprint: String,
    /// Source stage decisions, retaining their original order and duplicates.
    pub stage_decisions: Vec<WorkflowBoardCliImportPreparationStage>,
    /// Outstanding source decisions.
    pub unresolved_decisions: Vec<String>,
    /// Original predecessor specification identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predecessor_spec_id: Option<String>,
}

/// An original file reference and its declared identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowBoardCliImportPreparationInput {
    /// Original workspace-relative path, displayed without reading it.
    pub path: String,
    /// Original source digest.
    pub digest: String,
}

/// Preparation artifact metadata retained for inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowBoardCliImportPreparationArtifact {
    /// Source preparation area.
    pub stage: String,
    /// Original artifact path, displayed without reading it.
    pub path: String,
    /// Declared artifact digest.
    pub digest: String,
    /// Original artifact dependencies.
    pub inputs: Vec<WorkflowBoardCliImportPreparationInput>,
    /// Exact source design fields.
    pub fields: std::collections::BTreeMap<String, String>,
}

/// Read-only preparation structure with the full source document for unmapped semantics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportPreparationReview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_preparation_proposal: Option<super::WorkflowBoardCliNativePreparationProposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planning_decision_preview: Option<super::WorkflowBoardCliPlanningDecisionPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison_preview: Option<super::WorkflowBoardCliComparisonPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub testing_method_preview: Option<super::WorkflowBoardCliTestingMethodPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_preview: Option<super::WorkflowBoardCliStrategyPreview>,
    /// Validated command proposals, never imported acceptance or takeover authority.
    #[serde(default)]
    pub native_check_translations: Vec<WorkflowBoardCliImportNativeCheckTranslation>,
    #[serde(default)]
    pub native_check_alternatives: Vec<WorkflowBoardCliImportNativeCheckTranslation>,
    #[serde(default)]
    pub native_check_alternatives_truncated: bool,
    #[serde(default)]
    pub native_acceptance_plan_proposals: Vec<super::WorkflowBoardCliAcceptancePlanProposal>,
    #[serde(default)]
    pub native_acceptance_plan_proposals_truncated: bool,
    #[serde(default)]
    pub native_check_translation_diagnostics: Vec<String>,
    /// Manual/external source procedures retained as proposals; never active native procedures.
    #[serde(default)]
    pub native_manual_external_procedure_proposals:
        Vec<WorkflowBoardCliManualExternalProcedureProposal>,
    /// Exact source preparation format.
    pub schema_version: String,
    /// Original source assessment.
    pub assessment: WorkflowBoardCliImportPreparationAssessment,
    /// Governing context and requirement artifacts.
    pub spec_artifacts: Vec<WorkflowBoardCliImportPreparationArtifact>,
    /// Downstream planning artifacts.
    pub plan_artifacts: Vec<WorkflowBoardCliImportPreparationArtifact>,
    /// Original parsed source, including unknown extensions and absent optional fields.
    #[serde(default)]
    pub source_document: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportNativeCheckTranslation {
    pub criterion_id: String,
    pub method_id: String,
    pub kind: WorkflowBoardCliImportPreparationMethodKind,
    pub source_command: String,
    pub expected_observation: String,
    pub task_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable_when: Option<String>,
    pub planned_check: super::WorkflowBoardPlannedCheck,
    pub limitations: Vec<String>,
}

/// A source-backed manual or external procedure that still needs a native route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliManualExternalProcedureProposal {
    pub criterion_id: String,
    /// Exact original method ID; this proposal never allocates a native method identity.
    pub method_id: String,
    pub kind: WorkflowBoardCliImportPreparationMethodKind,
    /// Non-empty procedure from the original preparation record, not an active native procedure.
    pub procedure: String,
    pub expected_observation: String,
    /// Exact preparation source identity for revalidation before any native use.
    pub source_path: String,
    pub source_digest: String,
    pub task_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable_when: Option<String>,
    pub authority_boundary: super::WorkflowBoardCliAcceptanceProposalBoundary,
    pub requires_native_phase_confirmation: bool,
    pub requires_native_route_confirmation: bool,
    pub requires_native_approval: bool,
}

/// One discovered specification and its preparation source identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportSpecManifestEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance_receipt: Option<super::WorkflowBoardCliAcceptanceReceiptPreview>,
    /// Specification directory identity.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub spec_id: String,
    /// Discovered `SPEC.md` or `prd.md` path, when present.
    #[serde(deserialize_with = "deserialize_opt_artifact_key")]
    pub spec_path: Option<String>,
    /// Policy-2 preparation path, when present.
    #[serde(deserialize_with = "deserialize_opt_artifact_key")]
    pub preparation_path: Option<String>,
    /// Digest of the preparation file bytes, when present.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub preparation_digest: Option<String>,
    /// Policy version declared by the preparation record, when readable.
    pub preparation_policy_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor_spec_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_input_fingerprint: Option<String>,
    /// Well-formed preparation mappings, scoped to this source specification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation_acceptance_mappings: Option<Vec<WorkflowBoardCliImportPreparationMapping>>,
    /// Read-only source structure, independent of native gate eligibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation_review: Option<WorkflowBoardCliImportPreparationReview>,
    /// Reason a source preparation could not be structurally presented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation_review_error: Option<String>,
}

/// Fixed `"legion-cli"` source system marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowBoardCliImportSourceSystem {
    /// Imported from `.legion-cli/`.
    #[serde(rename = "legion-cli")]
    LegionCli,
}

/// Fixed `"legioncode"` subsequent-mutation owner marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliImportOwner {
    /// `LegionCode` owns all subsequent board mutations.
    Legioncode,
}

/// A file read during the source capture, identified by the digest of its raw bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliSourceInput {
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub path: String,
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub digest: String,
}

/// Bounded file inventory for a canonical CLI source capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliSourceInputManifest {
    pub capture_version: u8,
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub source_digest: String,
    pub file_count: usize,
    pub omitted_file_count: usize,
    pub files: Vec<WorkflowBoardCliSourceInput>,
}

/// Provenance, policy, and historical receipt metadata attached to `WorkflowCardDetail.cliImport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliImportProvenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistance_history: Option<super::WorkflowBoardCliAssistanceHistory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adoption: Option<super::WorkflowBoardCliAdoptionDraft>,
    /// Source system (`"legion-cli"`).
    pub source_system: WorkflowBoardCliImportSourceSystem,
    /// Source CLI directory relative path (e.g. `".legion-cli"`).
    #[serde(deserialize_with = "deserialize_artifact_key")]
    pub source_cli_dir: String,
    /// Preserved CLI `specId` (e.g. `"spec-t3-code"`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub source_spec_id: String,
    /// Ownership marker (`"legioncode"`).
    pub owner: WorkflowBoardCliImportOwner,
    /// Initial import ISO-8601 timestamp.
    pub imported_at: String,
    /// Most recent sync ISO-8601 timestamp.
    pub last_synced_at: String,
    /// Canonical SHA-256 digest of scanned `.legion-cli` inputs.
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub source_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_input_manifest: Option<WorkflowBoardCliSourceInputManifest>,
    /// Preserved CLI decision IDs (`D-*`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub decision_ids: Vec<String>,
    /// Preserved CLI assumption IDs (`ASM-*`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub assumption_ids: Vec<String>,
    /// Preserved acceptance criterion IDs (`AC-*`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub acceptance_criterion_ids: Vec<String>,
    /// Historical receipts imported from `.legion-cli`.
    pub historical_receipts: Vec<WorkflowBoardCliImportHistoricalReceipt>,
    /// Unsupported adopted policies and their acknowledgement statuses.
    pub unsupported_policies: Vec<WorkflowBoardCliImportUnsupportedPolicy>,
    /// Policy keys explicitly acknowledged by the operator.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub acknowledged_policies: Vec<String>,
    /// Notes for missing gitignored cache logs.
    pub missing_log_notes: Vec<WorkflowBoardCliImportMissingLogNote>,
    /// Relative paths of `.legion-cli` artifacts scanned into provenance.
    #[serde(deserialize_with = "deserialize_artifact_key_vec")]
    pub preserved_artifact_paths: Vec<String>,
    /// Optional summary of `workflow/assurance*.yaml` sidecars, if present.
    pub assurance_policy_summary: Option<String>,
}
