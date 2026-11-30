use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardLocalDeliveryInput {
    pub project_id: ProjectId,
    pub operation_id: String,
    pub operation_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WorkflowBoardLocalDeliveryObservation {
    Delivered {
        target_receipt_digest: String,
        artifact_identity: String,
    },
    Unknown {
        note: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardLocalDeliveryResult {
    pub observation: WorkflowBoardLocalDeliveryObservation,
    pub release: super::ProductReleaseSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardLocalDeliveryTargetDescriptor {
    pub operation: String,
    pub procedure: String,
}
