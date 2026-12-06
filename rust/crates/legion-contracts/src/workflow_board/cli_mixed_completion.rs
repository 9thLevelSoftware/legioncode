use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliMixedNativeField {
    Procedure,
    Phase,
    Boundary,
    Fixtures,
    Route,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMixedMethodDraft {
    pub id: String,
    pub kind: super::AcceptanceMethodKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argv: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub procedure: Option<String>,
    pub expected_observation: super::WorkflowBoardExpectedObservation,
    pub source_digest: String,
    pub required_local_fields: Vec<WorkflowBoardCliMixedNativeField>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMixedCriterionDraft {
    pub criterion_id: String,
    pub task_ids: Vec<String>,
    pub not_applicable_when: Option<String>,
    pub method_selection: super::WorkflowBoardCliImportMethodSelection,
    pub source_key: String,
    pub source_digest: String,
    pub methods: Vec<WorkflowBoardCliMixedMethodDraft>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMixedCatalogDraft {
    pub source_digest: String,
    pub manifest_digest: String,
    pub historical_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_source: Option<super::WorkflowBoardCliSourceInput>,
    pub criteria: Vec<WorkflowBoardCliMixedCriterionDraft>,
}
