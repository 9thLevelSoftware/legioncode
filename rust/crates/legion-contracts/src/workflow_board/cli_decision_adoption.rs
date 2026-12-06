use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliDecisionSourceProposal {
    pub graph: super::WorkflowDecisionGraph,
    pub decisions: Vec<super::WorkflowBoardCliDiscussDecision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreviewCliDecisionAdoptionInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliDecisionAdoptionVerdict {
    Adoptable,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliDecisionAdoptionPreview {
    pub schema_version: String,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub card_revision: u64,
    pub source_digest: String,
    pub spec_manifest_digest: String,
    pub existing_graph_digest: Option<String>,
    pub mapped_graph_digest: Option<String>,
    pub authority: super::WorkflowBoardCliPlanningAuthority,
    pub requires_native_resolution: bool,
    pub proposal: Option<WorkflowBoardCliDecisionSourceProposal>,
    pub graph_digest: Option<String>,
    pub comparisons: Vec<super::WorkflowBoardCliDesignComparison>,
    pub comparison_mapping_digest: Option<String>,
    pub comparison_selections: Vec<super::WorkflowBoardCliComparisonSelection>,
    pub verdict: WorkflowBoardCliDecisionAdoptionVerdict,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
    pub adoption_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAdoptCliDecisionGraphInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub expected_spec_manifest_digest: String,
    pub expected_adoption_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAdoptCliDecisionGraphResult {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub revision: u64,
    pub graph_digest: String,
    pub manifest_digest: String,
    pub recorded_by: String,
    pub recorded_at: String,
}
