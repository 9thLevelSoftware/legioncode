use super::ProductReleaseObservationResult;
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseNativeCheck {
    pub argv: Vec<String>,
    pub expected_exit_code: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_stdout: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunReleaseNativeCheckInput {
    pub project_id: ProjectId,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_baseline_id: Option<String>,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub criterion_id: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseNativeCheckPhase {
    Claimed,
    Settled,
    Completed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseNativeCheckReceipt {
    pub receipt_id: String,
    pub command_id: String,
    pub project_id: String,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub baseline_id: String,
    pub criterion_id: String,
    pub check_digest: String,
    pub source_identity: String,
    pub checkout_digest: String,
    pub source_digest: String,
    pub runner_digest: String,
    pub authorized_by: String,
    pub claimed_at: String,
    pub phase: ProductReleaseNativeCheckPhase,
    pub result: Option<ProductReleaseObservationResult>,
    pub exit_code: Option<i64>,
    pub stdout_digest: Option<String>,
    pub stdout_excerpt: Option<String>,
    pub stderr_excerpt: Option<String>,
    pub source_digest_after: Option<String>,
    pub runner_digest_after: Option<String>,
    pub completed_at: Option<String>,
    pub limitations: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseNativeCheckClaimSummary {
    pub receipt_id: String,
    pub candidate_id: String,
    pub criterion_id: String,
    pub source_identity: String,
    pub claimed_at: String,
}
