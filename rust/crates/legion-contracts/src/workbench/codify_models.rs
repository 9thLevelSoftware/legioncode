//! Compound Engineering ("Codify"), Artifact Archival, and `hermes-workflows` YAML import DTOs.

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::ids::{ProjectId, WorkbenchArchiveId, WorkbenchLessonId, WorkflowCardId};

use super::validators::{
    deserialize_opt_positive_u64, deserialize_opt_trimmed_non_empty, deserialize_positive_u64,
    deserialize_present_some, deserialize_present_trimmed_non_empty, deserialize_relative_path,
    deserialize_trimmed_non_empty, deserialize_trimmed_non_empty_vec,
};

/// Lifecycle state of a Codify [`LessonProposal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonProposalStatus {
    /// Captured from recurring incidents or failures; awaiting human review.
    Proposed,
    /// Approved by an operator and ready to apply.
    Approved,
    /// Dismissed by an operator without mutating repository files.
    Dismissed,
    /// Promoted and written to the target repository artifact after human approval.
    Applied,
}

impl LessonProposalStatus {
    /// Returns the wire string representation of this status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Approved => "approved",
            Self::Dismissed => "dismissed",
            Self::Applied => "applied",
        }
    }
}

/// Destination artifact kind targeted by a Codify [`LessonProposal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonTargetKind {
    /// Concise repo-map or convention update in `AGENTS.md`.
    AgentsMd,
    /// Custom lint rule in `oxlint-plugin-legioncode` with agent fix instructions.
    OxlintRule,
    /// `PreToolUse` rule entry in `.harness/policy.json`.
    AegisPolicy,
    /// Hook regression fixture under `.harness/hook_tests/`.
    AegisFixture,
    /// Reusable skill instructions under `.agents/skills/`.
    Skill,
    /// Offline or live evaluation case under `evals/`.
    EvalCase,
}

impl LessonTargetKind {
    /// Returns the wire string representation of this target kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentsMd => "agents_md",
            Self::OxlintRule => "oxlint_rule",
            Self::AegisPolicy => "aegis_policy",
            Self::AegisFixture => "aegis_fixture",
            Self::Skill => "skill",
            Self::EvalCase => "eval_case",
        }
    }
}

/// Human resolution action taken on a [`LessonProposal`] via `workbench.resolveLesson`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonResolutionAction {
    /// Mark the proposal approved for promotion.
    Approve,
    /// Reject and close the proposal without mutating files.
    Dismiss,
    /// Apply the approved proposal diff to `target_path`.
    Apply,
}

/// Human-gated Codify lesson proposal synthesized from recurring sensor or hook incidents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonProposal {
    /// Unique lesson proposal identifier.
    pub lesson_id: WorkbenchLessonId,
    /// Optional owning project identifier.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub project_id: Option<ProjectId>,
    /// Concise proposal title.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub title: String,
    /// Evidence summary describing why this lesson was proposed.
    pub summary: String,
    /// Destination artifact category.
    pub target_kind: LessonTargetKind,
    /// Safe relative workspace path of the target file.
    #[serde(deserialize_with = "deserialize_relative_path")]
    pub target_path: String,
    /// Reviewable unified diff or patch text (never auto-applied without human confirmation).
    pub proposed_diff: String,
    /// Check receipts, review runs, or log paths backing this proposal.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub source_refs: Vec<String>,
    /// Linked `BUG-*` or `metrics.jsonl` incident identifiers.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub incident_ids: Vec<String>,
    /// Number of observed recurrences (`>= 1`).
    #[serde(deserialize_with = "deserialize_positive_u64")]
    pub recurrence_count: u64,
    /// Current review lifecycle status.
    pub status: LessonProposalStatus,
    /// Optional principal that resolved the proposal.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub resolved_by: Option<String>,
    /// Optional operator note recorded during resolution.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub resolution_note: Option<String>,
    /// Creation ISO-8601 timestamp.
    pub created_at: String,
    /// Last update ISO-8601 timestamp.
    pub updated_at: String,
}

/// Sealed evidence bundle record stored in the Archive Vault (`.legion/archives/<id>/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveBundleRecord {
    /// Unique archive identifier.
    pub archive_id: WorkbenchArchiveId,
    /// Owning project identifier.
    pub project_id: ProjectId,
    /// Archived workflow card identifier (`null` for standalone workflow runs).
    pub card_id: Option<WorkflowCardId>,
    /// Archived workflow run identifier (`null` for card-only archives).
    pub run_id: Option<String>,
    /// Immutable SHA-256 digest of the archive manifest.
    pub manifest_digest: String,
    /// Safe relative workspace path to the archive bundle under `.legion/archives/`.
    pub bundle_path: String,
    /// Count of sealed artifacts inside the bundle (`>= 0`).
    pub artifact_count: u64,
    /// ISO-8601 timestamp when the archive was sealed.
    pub archived_at: String,
}

impl<'de> Deserialize<'de> for ArchiveBundleRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawArchiveBundleRecord {
            archive_id: WorkbenchArchiveId,
            project_id: ProjectId,
            card_id: Option<WorkflowCardId>,
            #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
            run_id: Option<String>,
            #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
            manifest_digest: String,
            #[serde(deserialize_with = "deserialize_relative_path")]
            bundle_path: String,
            artifact_count: u64,
            archived_at: String,
        }
        let raw = RawArchiveBundleRecord::deserialize(deserializer)?;
        if raw.card_id.is_none() && raw.run_id.is_none() {
            return Err(de::Error::custom(
                "expected an archive bundle bound to a non-null `cardId` or `runId`",
            ));
        }
        Ok(Self {
            archive_id: raw.archive_id,
            project_id: raw.project_id,
            card_id: raw.card_id,
            run_id: raw.run_id,
            manifest_digest: raw.manifest_digest,
            bundle_path: raw.bundle_path,
            artifact_count: raw.artifact_count,
            archived_at: raw.archived_at,
        })
    }
}

/// Node primitive kinds supported by the `hermes-workflows` YAML importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HermesYamlNodeKind {
    /// No-op or transform pass node.
    Pass,
    /// Conditional branch switch node.
    Switch,
    /// Scoped agent turn node with optional `result_contract` / `goal_mode`.
    AgentTask,
    /// External signal or human question wait node.
    Wait,
    /// Fan-out parallel branch node.
    Parallel,
    /// Fan-in synchronization join node.
    Join,
    /// Nested child workflow invocation node.
    Subworkflow,
    /// Terminal failure node.
    Fail,
}

/// Summary of an imported `hermes-workflows` DAG node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HermesYamlNodeSummary {
    /// Node identifier within the YAML workflow graph.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub node_id: String,
    /// Primitive node type.
    pub kind: HermesYamlNodeKind,
    /// Whether bounded `goal_mode` repair looping is enabled on this node.
    pub goal_mode: bool,
    /// Optional bounded turn cap when `goal_mode` is active (`null` otherwise).
    #[serde(deserialize_with = "deserialize_opt_positive_u64")]
    pub goal_max_turns: Option<u64>,
}

/// Request payload for `workbench.importHermesYaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HermesYamlImportInput {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Safe relative destination path (e.g. `.legion/workflows/triage.yaml`).
    #[serde(deserialize_with = "deserialize_relative_path")]
    pub file_name: String,
    /// Raw YAML workflow definition text.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub yaml_source: String,
    /// When `true`, validates and compiles without writing to disk.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub dry_run: Option<bool>,
}

/// Response payload for `workbench.importHermesYaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HermesYamlImportResult {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Relative workflow file path.
    #[serde(deserialize_with = "deserialize_relative_path")]
    pub file_name: String,
    /// Parsed workflow registration name.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub workflow_name: String,
    /// Parsed workflow version (`>= 1`).
    #[serde(deserialize_with = "deserialize_positive_u64")]
    pub version: u64,
    /// Human-readable trigger summaries extracted from the YAML definition.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub triggers: Vec<String>,
    /// Imported DAG node summaries.
    pub nodes: Vec<HermesYamlNodeSummary>,
    /// `true` when persisted to disk (`false` on `dryRun`).
    pub saved: bool,
    /// Non-fatal compatibility warnings.
    pub warnings: Vec<String>,
}
