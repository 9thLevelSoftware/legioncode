use super::{
    WorkflowBoardCliSourceInput, WorkflowBoardCliSourceRevisionRef,
    WorkflowBoardCliTitleTransitionCaptureIdentity,
};
use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliOriginalSourceRestorationSubject {
    pub schema_version: u32,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub expected_spec_digest: String,
    pub expected_source_epoch: WorkflowBoardCliSourceRevisionRef,
    pub genesis_review_command_id: String,
    pub original_native_spec_digest: String,
    pub original_capture: WorkflowBoardCliTitleTransitionCaptureIdentity,
    pub original_source_spec: WorkflowBoardCliSourceInput,
    pub original_title: String,
    pub current_native_title: String,
    pub subject_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAcceptCliOriginalSourceRestorationInput {
    pub command_id: String,
    pub subject: WorkflowBoardCliOriginalSourceRestorationSubject,
    pub reason: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliOriginalSourceRestorationReceipt {
    pub input: WorkflowBoardAcceptCliOriginalSourceRestorationInput,
    pub revision: u64,
    pub spec_digest: String,
    pub source_revision: WorkflowBoardCliSourceRevisionRef,
    pub restored_by: String,
    pub restored_at: String,
    pub receipt_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliOriginalSourceRestorationHistory {
    pub receipts: Vec<WorkflowBoardCliOriginalSourceRestorationReceipt>,
    pub truncated: bool,
}
