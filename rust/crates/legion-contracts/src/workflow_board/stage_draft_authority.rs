use crate::ids::{ProjectId, ThreadId, WorkflowCardId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardStageDraftStage {
    #[default]
    Spec,
    Plan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardStageDraftAuthorizationInput {
    #[serde(default)]
    pub stage: WorkflowBoardStageDraftStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_spec_digest: Option<String>,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub stage_run_id: String,
    pub thread_id: ThreadId,
    pub expected_revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardStageDraftAuthorizationStatus {
    Authorized,
    Revoked,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardStageDraftAuthorization {
    pub stage: WorkflowBoardStageDraftStage,
    pub spec_approval_id: Option<String>,
    pub spec_digest: Option<String>,
    pub authorization_id: Option<String>,
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub stage_run_id: String,
    pub thread_id: ThreadId,
    pub status: WorkflowBoardStageDraftAuthorizationStatus,
    pub allowed_proposal_kinds: Vec<String>,
    pub expires_at: Option<String>,
    pub requires_fresh_turn: bool,
}
