use super::{
    WorkflowBoardComponentAssuranceOutcome, WorkflowBoardComponentAssurancePhase,
    WorkflowBoardComponentAssuranceRunSubject, WorkflowBoardComponentAssuranceSourceSubject,
};
use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceSelection {
    pub plan_key: String,
    pub method_key: String,
    pub criterion_id: String,
    pub method_id: String,
    pub validator_id: String,
    pub asset_entry_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreviewComponentAssuranceInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub source: WorkflowBoardComponentAssuranceSelection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBindComponentAssuranceInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub source: WorkflowBoardComponentAssuranceSelection,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_binding_digest: Option<String>,
    pub subject: WorkflowBoardComponentAssuranceSourceSubject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssurancePreview {
    pub card_revision: u64,
    pub subject: WorkflowBoardComponentAssuranceSourceSubject,
    pub binding_digest: Option<String>,
    pub historical_approval_count: usize,
    pub acceptance_method_catalog: Option<Vec<super::AcceptanceMethodCatalogEntry>>,
    pub latest_receipt: Option<WorkflowBoardComponentAssuranceReceiptView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRunComponentAssuranceInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub source: WorkflowBoardComponentAssuranceSelection,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_binding_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceReceiptView {
    pub claim_id: String,
    pub receipt_digest: String,
    pub subject: WorkflowBoardComponentAssuranceRunSubject,
    pub phase: WorkflowBoardComponentAssurancePhase,
    pub outcome: Option<WorkflowBoardComponentAssuranceOutcome>,
    pub claimed_at: String,
    pub settled_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceCardState {
    pub source: WorkflowBoardComponentAssuranceSelection,
    pub binding_digest: String,
    pub latest_receipt: Option<WorkflowBoardComponentAssuranceReceiptView>,
}
