use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliIntegrationNativeField {
    Procedure,
    Phase,
    Boundary,
    Fixtures,
    Route,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliIntegrationMethodDraft {
    pub id: String,
    pub kind: super::AcceptanceMethodKind,
    pub source_command: String,
    pub argv: Vec<String>,
    pub expected_observation: super::WorkflowBoardExpectedObservation,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliIntegrationCriterionDraft {
    pub criterion_id: String,
    pub task_ids: Vec<String>,
    pub not_applicable_when: Option<String>,
    pub method_selection: super::WorkflowBoardCliImportMethodSelection,
    pub source_key: String,
    pub source_digest: String,
    pub methods: Vec<WorkflowBoardCliIntegrationMethodDraft>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliIntegrationCatalogDraft {
    pub source_digest: String,
    pub manifest_digest: String,
    pub historical_digest: String,
    pub integration_source: super::WorkflowBoardCliSourceInput,
    pub required_local_fields: Vec<WorkflowBoardCliIntegrationNativeField>,
    pub criteria: Vec<WorkflowBoardCliIntegrationCriterionDraft>,
}
