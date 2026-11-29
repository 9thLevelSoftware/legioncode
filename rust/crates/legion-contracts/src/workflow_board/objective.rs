//! Bounded authority for continuing explicitly approved Execute work.
use serde::{Deserialize, Serialize};

#[must_use]
pub fn is_objective_launch_key(key: &str) -> bool {
    key.starts_with("objective:") || key.starts_with("objective-review-v2:")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthorizeExecutionObjectiveInput {
    pub objective_id: String,
    pub project_id: String,
    pub environment_id: String,
    pub card_ids: Vec<String>,
    pub max_dispatches: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ObjectiveVerificationInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ObjectiveReviewInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviews: Option<Vec<ObjectiveReviewInput>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for_change_acceptance: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectiveReviewInput {
    pub card_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveReview {
    pub card_id: String,
    pub approval_id: String,
    pub authorized_card_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch_claim: Option<ObjectiveReviewClaim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveReviewClaim {
    pub stable_launch_key: String,
    pub source_digest: String,
    pub snapshot_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectiveVerificationInput {
    pub card_id: String,
    pub check_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveVerification {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch_claim: Option<ObjectiveCheckDispatchClaim>,
    pub card_id: String,
    pub check_id: String,
    pub approval_id: String,
    pub argv_digest: String,
    pub authorized_card_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveTask {
    pub card_id: String,
    pub task_id: String,
    pub contract_digest: String,
    pub approval_id: String,
    pub launch_config_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveAcceptedChange {
    pub card_id: String,
    pub approval_id: String,
    pub receipt_id: String,
    pub snapshot_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionObjectiveStatus {
    Running,
    Paused,
    Blocked,
    ExecutionComplete,
    Cancelled,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjective {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_checks: Option<ObjectiveReleaseChecks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_integration: Option<ObjectiveReleaseIntegration>,
    pub objective_id: String,
    pub project_id: String,
    pub environment_id: String,
    pub baseline_id: Option<String>,
    pub actor: String,
    pub session_id: String,
    pub tasks: Vec<ObjectiveTask>,
    pub max_dispatches: u32,
    pub checkout_bindings: std::collections::BTreeMap<String, ObjectiveCheckoutBinding>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub process_owners: std::collections::BTreeMap<String, ObjectiveProcessOwner>,
    pub revision: u64,
    pub status: ExecutionObjectiveStatus,
    pub blocker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ObjectiveVerification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ObjectiveReview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_reviews: Vec<ObjectiveReview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completed_reviews: Vec<ObjectiveReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for_change_acceptance: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_changes: Vec<ObjectiveAcceptedChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectiveReleaseChecks {
    pub candidate_id: String,
    pub candidate_digest: String,
    pub source_identity: String,
    pub integration_observation_id: String,
    pub actor: String,
    pub session_id: String,
    pub fingerprint: String,
    pub cursor: usize,
    pub targets: Vec<ObjectiveReleaseCheckTarget>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectiveReleaseCheckTarget {
    pub input: super::release::RunReleaseNativeCheckInput,
    pub observation: super::release::ProductReleaseCommandInput,
    pub receipt_id: Option<String>,
    pub observation_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectiveReleaseIntegration {
    pub git_proof: super::release::ProductReleaseGitIntegrationProof,
    pub command: super::release::ProductReleaseCommandInput,
    pub actor: String,
    pub session_id: String,
    pub request_digest: String,
    pub observation_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveProcessOwner {
    pub epoch: String,
    pub stage_run_id: String,
    pub thread_id: String,
    pub workflow_run_id: String,
    pub provider_run_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveDispatch {
    pub objective_id: String,
    pub sequence: u32,
    pub card_id: String,
    pub task_id: String,
    pub expected_revision: i64,
    pub stable_launch_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveCheckoutBinding {
    pub workspace_root: String,
    pub branch_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveCheckDispatchClaim {
    pub receipt_id: String,
    pub snapshot_digest: String,
    pub source_digest: String,
    pub runner_digest: String,
}
