use super::WorkflowBoardCliTitleTransitionPreflight;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSourceRevisionRef {
    pub epoch_id: String,
    pub subject_digest: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleSourceRevisionProposal {
    pub schema_version: String,
    pub proposal_id: String,
    pub proof: WorkflowBoardCliTitleTransitionPreflight,
    pub expected_source_epoch: Option<String>,
    pub proposal_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliSourceReviewDecision {
    Accept,
    Reject,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardReviewCliTitleSourceRevisionInput {
    pub command_id: String,
    pub proposal: WorkflowBoardCliTitleSourceRevisionProposal,
    pub decision: WorkflowBoardCliSourceReviewDecision,
    pub reason: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleSourceReviewReceipt {
    pub input: WorkflowBoardReviewCliTitleSourceRevisionInput,
    pub reviewed_by: String,
    pub reviewed_at: String,
    pub source_revision: Option<WorkflowBoardCliSourceRevisionRef>,
    pub mapping_receipt_id: Option<String>,
    pub receipt_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleSourceReviewHistory {
    pub receipts: Vec<WorkflowBoardCliTitleSourceReviewReceipt>,
    pub truncated: bool,
}
