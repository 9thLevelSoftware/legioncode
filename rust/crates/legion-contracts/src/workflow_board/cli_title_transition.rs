use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleTransitionPreflightInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub reconciliation_command_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleTransitionCaptureIdentity {
    pub capture_version: u8,
    pub source_digest: String,
    pub file_count: usize,
    pub omitted_file_count: usize,
    pub manifest_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliTitleTransitionProofStatus {
    Proven,
    Blocked,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliTitleTransitionAuthority {
    None,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliTitleTransitionObservationBoundary {
    CapturedSourceScan,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTitleTransitionPreflight {
    pub schema_version: u32,
    pub authority: WorkflowBoardCliTitleTransitionAuthority,
    pub observation_boundary: WorkflowBoardCliTitleTransitionObservationBoundary,
    pub receipt: super::WorkflowBoardCliTitleReconciliationReceipt,
    pub card_revision: u64,
    pub spec_digest: String,
    pub original_capture: WorkflowBoardCliTitleTransitionCaptureIdentity,
    pub current_capture: WorkflowBoardCliTitleTransitionCaptureIdentity,
    pub original_spec_digest: String,
    pub reconstructed_spec_digest: Option<String>,
    pub reconstructed_source_digest: Option<String>,
    pub captured_part_count: usize,
    pub captured_synthetic_part_count: usize,
    pub status: WorkflowBoardCliTitleTransitionProofStatus,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
    pub proof_digest: String,
}
