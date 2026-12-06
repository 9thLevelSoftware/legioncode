//! WebSocket RPC input/output contracts and method constants for `workbench.*`.

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::ids::{ProjectId, ProviderInstanceId, WorkbenchLessonId, WorkflowCardId};

use super::codify_models::{
    ArchiveBundleRecord, LessonProposal, LessonProposalStatus, LessonResolutionAction,
    LessonTargetKind,
};
use super::models::{AutonomyMode, HarnessRuleOverride, SandboxBackend};
use super::validators::{
    deserialize_present_positive_u64, deserialize_present_some,
    deserialize_present_trimmed_non_empty, deserialize_present_trimmed_non_empty_vec,
    deserialize_relative_path, deserialize_trimmed_non_empty,
};

/// Canonical wire method names for all 12 `workbench.*` RPC endpoints.
pub const WORKBENCH_WS_METHODS: &[&str] = &[
    "workbench.getContextPack",
    "workbench.refreshContextPack",
    "workbench.getHarnessHealth",
    "workbench.setAutonomyMode",
    "workbench.updateHarnessPolicy",
    "workbench.qualifyRuntime",
    "workbench.listLessons",
    "workbench.proposeLesson",
    "workbench.resolveLesson",
    "workbench.listArchives",
    "workbench.archiveRun",
    "workbench.importHermesYaml",
];

/// Input for `workbench.getContextPack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchGetContextPackInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional workflow card scope.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub card_id: Option<WorkflowCardId>,
    /// Optional workflow run scope.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub run_id: Option<String>,
}

/// Input for `workbench.refreshContextPack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchRefreshContextPackInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional workflow card scope.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub card_id: Option<WorkflowCardId>,
    /// Optional workflow run scope.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub run_id: Option<String>,
    /// Optional custom line budget threshold (`>= 1`, defaults to `150`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_positive_u64"
    )]
    pub repo_map_budget_lines: Option<u64>,
}

/// Input for `workbench.getHarnessHealth`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchGetHarnessHealthInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional workflow card scope for active human-gate and sensor filtering.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub card_id: Option<WorkflowCardId>,
}

/// Input for `workbench.setAutonomyMode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSetAutonomyModeInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Requested workspace autonomy mode.
    pub autonomy_mode: AutonomyMode,
}

/// Output for `workbench.setAutonomyMode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchSetAutonomyModeResult {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Persisted workspace autonomy mode.
    pub autonomy_mode: AutonomyMode,
    /// ISO-8601 update timestamp.
    pub updated_at: String,
}

/// Input for `workbench.updateHarnessPolicy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchUpdateHarnessPolicyInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Replacement set of human-authored harness rule overrides.
    pub overrides: Vec<HarnessRuleOverride>,
}

/// Output for `workbench.updateHarnessPolicy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchUpdateHarnessPolicyResult {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Persisted rule overrides.
    pub overrides: Vec<HarnessRuleOverride>,
    /// ISO-8601 update timestamp.
    pub updated_at: String,
}

/// Input for `workbench.qualifyRuntime`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchQualifyRuntimeInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Provider instance to probe and qualify.
    pub provider_instance_id: ProviderInstanceId,
    /// Optional preferred sandbox backend to probe.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub sandbox_backend: Option<SandboxBackend>,
}

/// Input for `workbench.listLessons`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchListLessonsInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional status filter.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub status: Option<LessonProposalStatus>,
}

/// Output for `workbench.listLessons`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchListLessonsResult {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Matching Codify lesson proposals.
    pub lessons: Vec<LessonProposal>,
}

/// Input for `workbench.proposeLesson`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchProposeLessonInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional client-supplied idempotency lesson ID.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub lesson_id: Option<WorkbenchLessonId>,
    /// Proposal title.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub title: String,
    /// Evidence summary.
    pub summary: String,
    /// Destination artifact category.
    pub target_kind: LessonTargetKind,
    /// Safe relative path to the target artifact.
    #[serde(deserialize_with = "deserialize_relative_path")]
    pub target_path: String,
    /// Proposed unified diff or patch text.
    pub proposed_diff: String,
    /// Optional supporting source references.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty_vec"
    )]
    pub source_refs: Option<Vec<String>>,
    /// Optional linked `BUG-*` or `metrics.jsonl` incident IDs.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty_vec"
    )]
    pub incident_ids: Option<Vec<String>>,
    /// Optional initial recurrence count (`>= 1`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_positive_u64"
    )]
    pub recurrence_count: Option<u64>,
}

/// Input for `workbench.resolveLesson`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchResolveLessonInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Lesson proposal identifier.
    pub lesson_id: WorkbenchLessonId,
    /// Human resolution action (`approve`, `dismiss`, or `apply`).
    pub action: LessonResolutionAction,
    /// Optional operator resolution note.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub note: Option<String>,
}

/// Output for `workbench.resolveLesson`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchResolveLessonResult {
    /// Updated lesson proposal record.
    pub lesson: LessonProposal,
}

/// Input for `workbench.listArchives`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchListArchivesInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional filter by card ID.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub card_id: Option<WorkflowCardId>,
    /// Optional filter by workflow run ID.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub run_id: Option<String>,
}

/// Output for `workbench.listArchives`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchListArchivesResult {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Matching sealed archive bundle records.
    pub archives: Vec<ArchiveBundleRecord>,
}

/// Input for `workbench.archiveRun` (requires at least one of `card_id` or `run_id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchArchiveRunInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Optional workflow card identifier to archive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_id: Option<WorkflowCardId>,
    /// Optional workflow run identifier to archive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

impl<'de> Deserialize<'de> for WorkbenchArchiveRunInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct RawArchiveRunInput {
            #[serde(rename = "projectId")]
            project: ProjectId,
            #[serde(
                rename = "cardId",
                default,
                deserialize_with = "deserialize_present_some"
            )]
            card: Option<WorkflowCardId>,
            #[serde(
                rename = "runId",
                default,
                deserialize_with = "deserialize_present_trimmed_non_empty"
            )]
            run: Option<String>,
        }
        let raw = RawArchiveRunInput::deserialize(deserializer)?;
        if raw.card.is_none() && raw.run.is_none() {
            return Err(de::Error::custom(
                "expected at least one of `cardId` or `runId`",
            ));
        }
        Ok(Self {
            project_id: raw.project,
            card_id: raw.card,
            run_id: raw.run,
        })
    }
}
