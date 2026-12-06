use super::{WorkflowBoardCliSourceRevisionRef, WorkflowBoardCliTitleTransitionCaptureIdentity};
use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSourceReturnSubject {
    pub schema_version: u32,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub expected_spec_digest: String,
    pub expected_source_epoch: WorkflowBoardCliSourceRevisionRef,
    pub genesis_review_command_id: String,
    pub source_capture: WorkflowBoardCliTitleTransitionCaptureIdentity,
    pub native_title: String,
    pub subject_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardReturnCliSourceForRevisionInput {
    pub command_id: String,
    pub subject: WorkflowBoardCliSourceReturnSubject,
    pub reason: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSourceReturnReceipt {
    pub input: WorkflowBoardReturnCliSourceForRevisionInput,
    pub revision: u64,
    pub spec_digest: String,
    pub source_revision: WorkflowBoardCliSourceRevisionRef,
    pub returned_by: String,
    pub returned_at: String,
    pub receipt_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSourceReturnHistory {
    pub receipts: Vec<WorkflowBoardCliSourceReturnReceipt>,
    pub truncated: bool,
}
