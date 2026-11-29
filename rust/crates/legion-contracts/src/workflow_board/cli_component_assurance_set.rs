use super::{
    AcceptanceMethodCatalogEntry, WorkflowBoardComponentAssuranceBinding,
    WorkflowBoardComponentAssuranceCardState, WorkflowBoardComponentAssurancePreview,
    WorkflowBoardComponentAssuranceSelection, WorkflowBoardComponentAssuranceSourceSubject,
};
use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceBindSetInput {
    pub command_id: String,
    pub card_id: String,
    pub expected_revision: u64,
    pub expected_set_digest: Option<String>,
    pub expected_binding_digest: Option<String>,
    pub subjects: Vec<WorkflowBoardComponentAssuranceSourceSubject>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceBindingSet {
    pub schema_version: String,
    pub set_digest: String,
    pub input: WorkflowBoardComponentAssuranceBindSetInput,
    pub members: Vec<WorkflowBoardComponentAssuranceBinding>,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub recorded_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreviewComponentAssuranceSetInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub source: Vec<WorkflowBoardComponentAssuranceSelection>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBindComponentAssuranceSetInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub source: Vec<WorkflowBoardComponentAssuranceSelection>,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_set_digest: Option<String>,
    pub expected_binding_digest: Option<String>,
    pub subjects: Vec<WorkflowBoardComponentAssuranceSourceSubject>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceSetPreview {
    pub card_revision: u64,
    pub set_digest: Option<String>,
    pub binding_digest: Option<String>,
    pub members: Vec<WorkflowBoardComponentAssurancePreview>,
    pub acceptance_method_catalog: Vec<AcceptanceMethodCatalogEntry>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardGetComponentAssuranceSetInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceSetState {
    pub set_digest: Option<String>,
    pub members: Vec<WorkflowBoardComponentAssuranceCardState>,
    pub acceptance_method_catalog: Vec<AcceptanceMethodCatalogEntry>,
}
