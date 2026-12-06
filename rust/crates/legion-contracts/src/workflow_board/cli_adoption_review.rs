use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAdoptionReview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_assurance: Option<super::WorkflowBoardComponentAssuranceCardState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_catalog_draft: Option<super::WorkflowBoardCliIntegrationCatalogDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixed_catalog_draft: Option<super::WorkflowBoardCliMixedCatalogDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_catalog_draft: Option<super::WorkflowBoardCliMethodCatalogDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_input_plan: Option<super::WorkflowBoardPlanDocument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_completion: Option<super::WorkflowBoardCliMethodCompletionReview>,
    pub source_digest: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_omits_granularity: bool,
    pub spec: WorkflowBoardCliAdoptionPhaseReview,
    pub plan: WorkflowBoardCliAdoptionPhaseReview,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_plan: Option<super::WorkflowBoardPlanDocument>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAdoptionPhaseReview {
    pub status: WorkflowBoardCliAdoptionPhaseStatus,
    pub manifest_digest: Option<String>,
    pub subject_digest: Option<String>,
    pub predecessor_receipt_id: Option<String>,
    pub current_receipt_id: Option<String>,
    pub approved_spec_receipt_id: Option<String>,
    pub blocker: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliAdoptionPhaseStatus {
    Pending,
    Blocked,
    Confirmable,
    Confirmed,
    Approved,
}
