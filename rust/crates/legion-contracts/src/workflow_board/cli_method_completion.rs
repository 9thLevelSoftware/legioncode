use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliHistoricalMethodChoices {
    pub schema_version: WorkflowBoardCliMethodHistorySchema,
    pub source_digest: String,
    pub spec_id: String,
    pub source_path: String,
    pub source_file_digest: Option<String>,
    pub state: WorkflowBoardCliMethodHistoryState,
    pub receipt: Option<super::WorkflowBoardCliAcceptanceReceiptPreview>,
    pub digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliMethodHistorySchema {
    #[serde(rename = "legioncode-cli-method-history/v1")]
    V1,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliMethodHistoryState {
    Absent,
    Captured,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliNativeMethodRoute {
    ManualHumanObservation,
    ExternalHumanObservation,
    IntegrationCommand,
    TaskCommand,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliLocalMethodFacts {
    pub criterion_id: String,
    pub method_id: String,
    pub phase: super::WorkflowBoardAcceptancePhase,
    pub boundary: super::WorkflowBoardAcceptanceBoundary,
    pub fixtures: Vec<String>,
    pub route: WorkflowBoardCliNativeMethodRoute,
    pub external_source: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCompleteCliMethodCatalogInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub receipt_id: String,
    pub expected_revision: u64,
    pub expected_plan_digest: String,
    pub expected_manifest_digest: String,
    pub expected_catalog_digest: String,
    pub expected_historical_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub local_methods: Vec<WorkflowBoardCliLocalMethodFacts>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMethodCompletionResult {
    pub receipt_id: String,
    pub receipt_digest: String,
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub card_revision: u64,
    pub plan_digest: String,
    pub manifest_digest: String,
    pub catalog_digest: String,
    pub historical_digest: String,
    pub spec_receipt_id: String,
    pub spec_receipt_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub recorded_by: String,
    pub recorded_at: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliHumanMethodKind {
    Manual,
    External,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliNativeMethodField {
    Phase,
    Boundary,
    Fixtures,
    Route,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliHumanMethodDraft {
    pub id: String,
    pub kind: WorkflowBoardCliHumanMethodKind,
    pub procedure: String,
    pub expected_observation: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMethodCatalogCriterionDraft {
    pub criterion_id: String,
    pub task_ids: Vec<String>,
    pub not_applicable_when: Option<String>,
    pub method_selection: super::WorkflowBoardCliImportMethodSelection,
    pub source_key: String,
    pub source_digest: String,
    pub methods: Vec<WorkflowBoardCliHumanMethodDraft>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMethodCatalogDraft {
    pub source_digest: String,
    pub manifest_digest: String,
    pub historical_digest: String,
    pub required_local_fields: Vec<WorkflowBoardCliNativeMethodField>,
    pub criteria: Vec<WorkflowBoardCliMethodCatalogCriterionDraft>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliMethodCompletionStatus {
    Pending,
    Confirmable,
    Confirmed,
    Stale,
    Blocked,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMethodCompletionReview {
    pub status: WorkflowBoardCliMethodCompletionStatus,
    pub expected_revision: u64,
    pub plan_digest: Option<String>,
    pub manifest_digest: Option<String>,
    pub catalog_digest: Option<String>,
    pub historical_digest: Option<String>,
    pub predecessor_receipt_id: Option<String>,
    pub receipt: Option<WorkflowBoardCliMethodCompletionResult>,
    pub blocker: Option<String>,
}
