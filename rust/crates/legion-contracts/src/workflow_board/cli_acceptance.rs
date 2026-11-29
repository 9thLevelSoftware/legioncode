use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliAcceptanceStatus {
    Passed,
    Failed,
    NotApplicable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliReceiptBoundary {
    Unrecorded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAcceptanceReceiptHeader {
    pub schema_version: String,
    pub spec_id: String,
    pub plan_fingerprint: String,
    pub approval_id: String,
    pub product_fingerprint: String,
    pub recorded_at: String,
    pub recorded_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAcceptanceEntryPreview {
    pub criterion_id: String,
    pub source_status: WorkflowBoardCliAcceptanceStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_method: Option<super::WorkflowBoardCliImportPreparationMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable_when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_digest: Option<String>,
    pub boundary: WorkflowBoardCliReceiptBoundary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAcceptanceReceiptPreview {
    pub source_path: String,
    pub source_digest: String,
    pub status: super::WorkflowBoardCliImportHistoricalStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<WorkflowBoardCliAcceptanceReceiptHeader>,
    pub entries: Vec<WorkflowBoardCliAcceptanceEntryPreview>,
    pub truncated: bool,
    pub diagnostics: Vec<String>,
    pub source_document: serde_json::Value,
}
