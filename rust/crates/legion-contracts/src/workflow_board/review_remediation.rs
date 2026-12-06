use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardGetReviewRemediationInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardReviewRemediationDisposition {
    Fixed,
    Dismiss,
    AcceptRisk,
    Defer,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardQualifyReviewFindingInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub command_id: String,
    pub expected_subject_digest: String,
    pub finding_id: String,
    pub disposition: WorkflowBoardReviewRemediationDisposition,
    pub reason: String,
    pub scope: String,
    pub owner: Option<String>,
    pub verification_review_id: Option<String>,
    #[serde(default)]
    pub check_receipt_ids: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardReviewRemediationQualification {
    pub qualification_id: String,
    pub qualification_digest: String,
    pub finding_id: String,
    pub disposition: WorkflowBoardReviewRemediationDisposition,
    pub reason: String,
    pub scope: String,
    pub owner: Option<String>,
    pub source_digest: String,
    pub snapshot_digest: String,
    pub spec_digest: Option<String>,
    pub plan_digest: Option<String>,
    pub tasks_digest: Option<String>,
    pub verification_review_id: Option<String>,
    pub check_receipt_ids: Vec<String>,
    pub qualified_by: String,
    pub qualified_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardReviewRemediationObligation {
    pub finding_id: String,
    pub origin_review_id: String,
    pub origin_finding_digest: String,
    pub summary: Option<String>,
    pub severity: Option<String>,
    pub status: String,
    pub reason: Option<String>,
    pub qualification: Option<WorkflowBoardReviewRemediationQualification>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardReviewRemediationSnapshot {
    pub card_revision: u64,
    pub subject_digest: String,
    pub obligations: Vec<WorkflowBoardReviewRemediationObligation>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardQualifyReviewFindingResult {
    pub qualification_id: String,
    pub qualification_digest: String,
    pub snapshot: WorkflowBoardReviewRemediationSnapshot,
}
