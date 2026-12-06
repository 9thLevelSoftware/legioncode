use super::ProductIntegrationRefHistory;
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefPreviewInput {
    pub project_id: ProjectId,
    pub candidate_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefAuthority {
    pub release_revision: u64,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub evidence_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefSubject {
    pub authority: ProductIntegrationRefAuthority,
    pub repository_digest: String,
    pub checkout_digest: String,
    pub source_digest: String,
    pub git_runner_digest: String,
    pub target_ref: String,
    pub expected_old_commit: Option<String>,
    pub desired_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductAdvanceIntegrationRefInput {
    pub project_id: ProjectId,
    pub command_id: String,
    pub subject: ProductIntegrationRefSubject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefPreview {
    pub subject: ProductIntegrationRefSubject,
    pub can_advance: bool,
    pub target_state: ProductIntegrationRefTargetState,
    pub current_claim: Option<ProductIntegrationRefReceipt>,
    pub latest_receipt: Option<ProductIntegrationRefReceipt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductIntegrationRefTargetState {
    CanAdvance,
    Current,
    Diverged,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductIntegrationRefPhase {
    Claimed,
    Advanced,
    RefChanged,
    Unavailable,
    InDoubt,
    Reconciled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefReceipt {
    pub claim_id: String,
    pub receipt_digest: String,
    pub subject: ProductIntegrationRefSubject,
    pub phase: ProductIntegrationRefPhase,
    pub observed_commit: Option<String>,
    pub note: Option<String>,
    pub claimed_at: String,
    pub settled_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefRecoveryInput {
    pub project_id: ProjectId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefRecovery {
    pub unresolved: Vec<ProductIntegrationRefReceipt>,
    pub truncated: bool,
    pub recently_reconciled: Vec<ProductIntegrationRefReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_ref_history: Option<ProductIntegrationRefHistory>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefReconcileInput {
    pub project_id: ProjectId,
    pub claim_id: String,
    pub expected_receipt_digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductIntegrationRefObservation {
    Desired,
    Different,
    Missing,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefSettlement {
    pub receipt: ProductIntegrationRefReceipt,
    pub observation: ProductIntegrationRefObservation,
    pub observed_commit: Option<String>,
}
