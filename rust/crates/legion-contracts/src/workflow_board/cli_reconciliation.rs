use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleReconciliation {
    pub schema_version: u32,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub expected_spec_digest: String,
    pub imported_source_digest: String,
    pub current_source_digest: String,
    pub source_spec_id: String,
    pub source_spec_path: String,
    pub source_spec_digest: String,
    pub original_title: String,
    pub current_native_title: String,
    pub proposed_title: String,
    pub subject_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreviewCliTitleReconciliationInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAcceptCliTitleReconciliationInput {
    pub command_id: String,
    pub subject: WorkflowBoardCliTitleReconciliation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleReconciliationReceipt {
    pub command_id: String,
    pub subject: WorkflowBoardCliTitleReconciliation,
    pub revision: u64,
    pub spec_digest: String,
    pub accepted_by: String,
    pub accepted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleReconciliationHistory {
    pub receipts: Vec<WorkflowBoardCliTitleReconciliationReceipt>,
    pub truncated: bool,
}
