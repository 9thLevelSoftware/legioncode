//! Project design revisions and explicit review records.

use serde::{Deserialize, Serialize};

#[path = "design_dependencies.rs"]
mod dependencies;
pub use dependencies::{design_artifact_dependency_closure, validate_design_artifact_dependencies};

use crate::ids::{ProjectId, WorkflowCardId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductDesignArea {
    Product,
    Ux,
    Domain,
    Architecture,
    Interfaces,
    Quality,
    Operations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductDesignDisposition {
    Required,
    NotApplicable,
    Conditional,
    Unassessed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductDesignArtifactKind {
    Document,
    Interaction,
    Schema,
    Prototype,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignAreaEntry {
    pub area: ProductDesignArea,
    pub disposition: ProductDesignDisposition,
    pub rationale: String,
    pub source_refs: Vec<String>,
    pub artifact_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignSourceInput {
    pub path: String,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignInspectSourcesInput {
    pub project_id: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_id: Option<WorkflowCardId>,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignInspectSourcesResult {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_id: Option<WorkflowCardId>,
    pub sources: Vec<ProductDesignSourceInput>,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignArtifact {
    pub id: String,
    pub title: String,
    pub kind: ProductDesignArtifactKind,
    pub content: String,
    pub requirement_ids: Vec<String>,
    pub source_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_inputs: Vec<ProductDesignSourceInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on_artifact_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignContent {
    pub title: String,
    pub areas: Vec<ProductDesignAreaEntry>,
    pub artifacts: Vec<ProductDesignArtifact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignFinding {
    pub id: String,
    pub summary: String,
    pub blocking: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignReviewInput {
    pub scope: String,
    pub procedure: String,
    pub findings: Vec<ProductDesignFinding>,
    pub limitations: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDesignReview {
    #[serde(flatten)]
    pub content: ProductDesignReviewInput,
    pub reviewed_by: String,
    pub reviewed_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downstream_impact_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProductDesignAction {
    SaveDraft {
        content: ProductDesignContent,
    },
    SubmitDraft {
        design_id: String,
    },
    RecordReview {
        design_id: String,
        digest: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_downstream_impact_digest: Option<String>,
        review: ProductDesignReviewInput,
    },
    AcceptDesign {
        design_id: String,
        digest: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignCommandInput {
    pub command_id: String,
    pub project_id: ProjectId,
    pub expected_revision: u64,
    pub expected_baseline_id: Option<String>,
    pub action: ProductDesignAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDesignRevision {
    pub design_id: String,
    pub digest: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub baseline_current: bool,
    pub status: super::product::ProductTargetStatus,
    pub content: ProductDesignContent,
    pub structural_issues: Vec<String>,
    pub review: Option<ProductDesignReview>,
    pub created_by: String,
    pub created_at: String,
    pub accepted_by: Option<String>,
    pub accepted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDesignSnapshot {
    pub project_id: String,
    pub revision: u64,
    pub current_baseline_id: Option<String>,
    pub accepted: Option<ProductDesignRevision>,
    pub draft: Option<ProductDesignRevision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downstream_impact: Option<ProductDesignDownstreamImpact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignAffectedWork {
    pub card_id: String,
    pub system_design_required: bool,
    pub capability_ids: Vec<String>,
    pub plan_digest: Option<String>,
    pub approval_ids: Vec<String>,
    pub subject_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignDownstreamImpact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_impact: Option<ProductDesignArtifactImpact>,
    pub digest: Option<String>,
    pub complete: bool,
    pub replaces_accepted_design: bool,
    pub affected_work: Vec<ProductDesignAffectedWork>,
    pub diagnostic: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductDesignArtifactChangeKind {
    Added,
    Modified,
    Removed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignArtifactChange {
    pub artifact_id: String,
    pub change: ProductDesignArtifactChangeKind,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDesignArtifactImpact {
    pub changes: Vec<ProductDesignArtifactChange>,
    pub affected_artifact_ids: Vec<String>,
    pub affected_requirement_ids: Vec<String>,
    pub non_artifact_content_changed: bool,
    pub complete: bool,
    pub diagnostic: Option<String>,
}
