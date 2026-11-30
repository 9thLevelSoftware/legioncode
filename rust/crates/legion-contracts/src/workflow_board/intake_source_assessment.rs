use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardIntakeSourceAssessment {
    pub card_id: WorkflowCardId,
    pub project_id: ProjectId,
    pub revision: u64,
    pub spec_digest: Option<String>,
    pub observation_boundary: WorkflowBoardIntakeSourceBoundary,
    pub sources: Vec<WorkflowBoardIntakeSourceAssessmentRow>,
    pub uncaptured_probe_paths: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardIntakeSourceBoundary {
    CurrentRegisteredProjectRoot,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardIntakeSourceAssessmentRow {
    pub path: String,
    pub captured_digest: String,
    pub current_digest: Option<String>,
    pub status: WorkflowBoardIntakeSourceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<WorkflowBoardIntakeSourceUnavailableReason>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardIntakeSourceStatus {
    Unchanged,
    Changed,
    Missing,
    Unavailable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardIntakeSourceUnavailableReason {
    LinkedPath,
    NotRegularFile,
    PermissionDenied,
    TooLarge,
    UnstablePath,
    IoUnavailable,
}
