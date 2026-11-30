use super::{ProductIntegrationRefPhase, ProductIntegrationRefSubject};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefHistory {
    pub schema_version: String,
    pub historical_only: bool,
    pub observation_boundary: String,
    pub restored_authority: String,
    pub omitted: Vec<String>,
    pub receipts: Vec<ProductIntegrationRefHistoricalReceipt>,
    pub reconciliations: Vec<ProductIntegrationRefHistoricalReconciliation>,
    pub digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefHistoricalReceipt {
    pub source_project_id: String,
    pub claim_id: String,
    pub receipt_digest: String,
    pub subject: ProductIntegrationRefSubject,
    pub phase: ProductIntegrationRefPhase,
    pub observed_commit: Option<String>,
    pub claimed_at: String,
    pub settled_at: Option<String>,
    pub note_digest: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntegrationRefHistoricalReconciliation {
    pub source_project_id: String,
    pub claim_id: String,
    pub reconciliation_digest: String,
    pub prior_receipt_digest: String,
    pub receipt_digest: String,
    pub prior_phase: ProductIntegrationRefPhase,
    pub observed_commit: String,
    pub observed_by: String,
    pub observed_at: String,
    pub note_digest: String,
}
