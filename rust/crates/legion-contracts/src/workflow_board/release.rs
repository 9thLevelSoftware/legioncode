//! Immutable release scope and candidate-bound manual observations.
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};
#[path = "release_local_target.rs"]
mod local_target;
#[path = "release_check.rs"]
mod native_check;
pub use local_target::*;
pub use native_check::*;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseCommandInput {
    pub project_id: ProjectId,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_baseline_id: Option<String>,
    pub action: ProductReleaseAction,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProductReleaseAction {
    AuthorizeException {
        candidate_id: String,
        candidate_digest: String,
        requirement_id: String,
        criterion_id: String,
        operation: String,
        reason: String,
        consequences: String,
        owner: String,
        revisit_condition: String,
        compensating_measures: Option<String>,
    },
    RevokeException {
        exception_id: String,
        exception_digest: String,
    },
    AuthorizeDelivery {
        candidate_id: String,
        candidate_digest: String,
        operation: String,
        procedure: String,
    },
    StartDelivery {
        operation_id: String,
        operation_digest: String,
    },
    RevokeDelivery {
        operation_id: String,
        operation_digest: String,
    },
    RecordDeliveryOutcome {
        operation_id: String,
        operation_digest: String,
        outcome: ProductReleaseDeliveryOutcomeKind,
        artifact_identity: String,
        source_identity: String,
        destination: String,
        procedure: String,
        observation_summary: String,
        limitations: String,
        remote_identity: Option<String>,
    },
    CreateCandidate {
        content: ProductReleaseContent,
    },
    RecordObservation {
        candidate_id: String,
        candidate_digest: String,
        observation: ProductReleaseObservationInput,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseContent {
    pub title: String,
    pub accepted_change_receipt_ids: Vec<String>,
    pub capability_ids: Vec<String>,
    pub artifact_identity: String,
    pub source_identity: String,
    pub destination: String,
    pub criteria: Vec<ProductReleaseCriterion>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseCriterion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_check: Option<ProductReleaseNativeCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_window_seconds: Option<u64>,
    pub id: String,
    pub subject_kind: ProductReleaseSubjectKind,
    pub subject_id: String,
    pub phase: ProductReleasePhase,
    pub procedure: String,
    pub expected_observation: String,
    pub access_ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_setup: Option<ProductReleaseAccessSetup>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseAccessSetup {
    pub capability: String,
    pub environment: String,
    pub owner: String,
    pub setup_action: String,
    pub validation_procedure: String,
    pub expected_observation: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseAccessStatus {
    Pending,
    Failed,
    Simulated,
    Validated,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseAccessDependency {
    pub criterion_id: String,
    pub status: ProductReleaseAccessStatus,
    pub observation_id: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseSubjectKind {
    Journey,
    Requirement,
    FinishCondition,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleasePhase {
    PreDelivery,
    PostDelivery,
    Ongoing,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseObservationKind {
    Integration,
    Verification,
    Delivery,
    AccessValidation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseObservationResult {
    Passed,
    Failed,
    Pending,
    Error,
    Inconclusive,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseObservationInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_check_receipt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_integration_anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_window: Option<ProductReleaseObservationWindow>,
    #[serde(default)]
    pub integrated_receipt_ids: Vec<String>,
    pub kind: ProductReleaseObservationKind,
    pub criterion_id: Option<String>,
    pub artifact_identity: String,
    pub source_identity: String,
    pub destination: String,
    pub result: ProductReleaseObservationResult,
    pub boundary: ProductReleaseObservationBoundary,
    pub observation_summary: String,
    pub procedure: String,
    pub limitations: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseObservationWindow {
    pub operation_id: String,
    pub operation_digest: String,
    pub delivered_outcome_sequence: u64,
    pub started_at: String,
    pub ended_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseGitAcceptedChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_version: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_source_digest: Option<String>,
    pub receipt_id: String,
    pub commit_sha: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductReleaseGitIntegrationProof {
    pub anchor_commit: String,
    pub accepted_changes: Vec<ProductReleaseGitAcceptedChange>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseObservation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_integration_proof: Option<ProductReleaseGitIntegrationProof>,
    pub observation_id: String,
    pub input: ProductReleaseObservationInput,
    pub observed_by: String,
    pub observed_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Baseline currency, readiness, observed delivery, and verified scope are independent facts"
)]
pub struct ProductReleaseCandidate {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native_check_receipts: Vec<ProductReleaseNativeCheckReceipt>,
    #[serde(default)]
    pub delivery_constraints_ready: bool,
    #[serde(default)]
    pub required_exception_criterion_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_exceptions: Vec<ProductReleaseException>,
    pub candidate_id: String,
    pub digest: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub baseline_current: bool,
    pub content: ProductReleaseContent,
    pub approved_by: String,
    pub approved_at: String,
    pub observations: Vec<ProductReleaseObservation>,
    #[serde(default)]
    pub integration_verified: bool,
    pub pre_delivery_ready: bool,
    pub delivery_observed: bool,
    pub scope_verified: bool,
    pub remaining_capability_ids: Vec<String>,
    pub blockers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub access_dependencies: Vec<ProductReleaseAccessDependency>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseCandidateHistoryEntry {
    pub candidate_id: String,
    pub digest: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub title: String,
    pub artifact_identity: String,
    pub source_identity: String,
    pub destination: String,
    pub approved_by: String,
    pub approved_at: String,
    pub historical_only: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseCandidateHistory {
    pub candidates: Vec<ProductReleaseCandidateHistoryEntry>,
    pub truncated: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseAcceptedChange {
    pub id: String,
    pub card_id: String,
    pub title: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseSnapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved_native_check_claims: Vec<ProductReleaseNativeCheckClaimSummary>,
    #[serde(default)]
    pub unresolved_native_check_claims_truncated: bool,
    #[serde(default)]
    pub delivery_operations: Vec<ProductReleaseDeliveryOperation>,
    pub project_id: String,
    pub revision: u64,
    pub current_baseline_id: Option<String>,
    pub current_candidate: Option<ProductReleaseCandidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_history: Option<ProductReleaseCandidateHistory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_completion: Option<ProductTargetCompletion>,
    pub eligible_accepted_changes: Vec<ProductReleaseAcceptedChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductTargetCompletionStatus {
    Incomplete,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductFinishConditionStatus {
    MissingCriterion,
    Pending,
    Unverified,
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductFinishConditionCompletion {
    pub id: String,
    pub statement: String,
    pub status: ProductFinishConditionStatus,
    pub observation_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductTargetCompletion {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_candidate_ids: Vec<String>,
    #[serde(default)]
    pub evidence_truncated: bool,
    pub status: ProductTargetCompletionStatus,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub candidate_id: Option<String>,
    pub accepted_capability_count: usize,
    pub delivered_capability_ids: Vec<String>,
    pub verified_capability_ids: Vec<String>,
    pub remaining_capability_ids: Vec<String>,
    pub previous_baseline_id: Option<String>,
    pub added_capability_ids: Vec<String>,
    pub removed_capability_ids: Vec<String>,
    pub finish_conditions: Vec<ProductFinishConditionCompletion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement_traceability: Option<ProductRequirementTraceability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementTraceability {
    pub rows: Vec<ProductRequirementTrace>,
    pub truncated: bool,
    pub design_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<ProductRequirementTraceCursor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductRequirementTraceCursor {
    pub baseline_id: String,
    pub after_requirement_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardGetRequirementTracePageInput {
    pub project_id: ProjectId,
    pub expected_baseline_id: String,
    pub after_requirement_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementTrace {
    pub requirement_id: String,
    pub capability_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decision_links: Vec<ProductRequirementDecisionTrace>,
    pub design_artifact_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub design_dependency_artifact_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub design_dependencies_omitted: bool,
    pub work: Vec<ProductRequirementWorkTrace>,
    pub work_truncated: bool,
    pub release: ProductRequirementReleaseTrace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementDecisionTrace {
    pub card_id: String,
    pub decision_id: String,
    pub status: ProductRequirementDecisionStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductRequirementDecisionStatus {
    Accepted,
    Open,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementWorkTrace {
    pub card_id: String,
    pub plan_approval_id: Option<String>,
    pub plan_criterion_refs: Vec<ProductRequirementPlanCriterionRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_outcome_refs: Vec<ProductRequirementPlanOutcomeRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_trace_gaps: Vec<ProductRequirementPlanTraceGap>,
    pub truncated: bool,
}

/// An explicit group in this card's approved Plan, not a direct Product requirement mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementPlanOutcomeRef {
    pub outcome_id: String,
    pub criterion_ids: Vec<String>,
    pub task_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementPlanTraceGap {
    pub kind: ProductRequirementPlanTraceGapKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductRequirementPlanTraceGapKind {
    MissingCurrentPlanApproval,
    StalePlanApproval,
    StaleProductGovernance,
    UnavailableAuthoredPlan,
    AuthoredPlanIdentityMismatch,
    InvalidOutcomeCoverage,
    MissingOperativeTask,
    MissingOperativeCriterion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementPlanCriterionRef {
    pub task_id: String,
    pub criterion_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementReleaseTrace {
    pub status: ProductRequirementTraceStatus,
    pub candidate_id: Option<String>,
    pub criteria: Vec<ProductRequirementCriterionTrace>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductRequirementTraceStatus {
    MissingCandidate,
    OutsideCandidate,
    MissingCriterion,
    Pending,
    Unverified,
    Stale,
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRequirementCriterionTrace {
    pub criterion_id: String,
    pub observation_id: Option<String>,
    pub status: ProductRequirementTraceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseObservationBoundary {
    Real,
    Simulated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseDeliveryStatus {
    Authorized,
    Started,
    Unknown,
    Delivered,
    Failed,
    NotPerformed,
    Revoked,
    Superseded,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductReleaseDeliveryOutcomeKind {
    Delivered,
    Failed,
    NotPerformed,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseDeliveryOutcome {
    #[serde(default)]
    pub sequence: u64,
    pub outcome: ProductReleaseDeliveryOutcomeKind,
    pub observation_summary: String,
    pub limitations: String,
    pub remote_identity: Option<String>,
    pub observed_by: String,
    pub observed_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseDeliveryOperation {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exception_ids: Vec<String>,
    pub operation_id: String,
    pub digest: String,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub artifact_identity: String,
    pub source_identity: String,
    pub destination: String,
    pub operation: String,
    pub procedure: String,
    pub authorized_by: String,
    pub authorized_at: String,
    pub status: ProductReleaseDeliveryStatus,
    pub started_by: Option<String>,
    pub started_at: Option<String>,
    #[serde(deserialize_with = "deserialize_delivery_outcomes")]
    pub outcomes: Vec<ProductReleaseDeliveryOutcome>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductReleaseException {
    pub exception_id: String,
    pub digest: String,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub requirement_id: String,
    pub criterion_id: String,
    pub operation: String,
    pub reason: String,
    pub consequences: String,
    pub owner: String,
    pub revisit_condition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compensating_measures: Option<String>,
    pub authorized_by: String,
    pub authorized_session: String,
    pub authorized_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
}

fn deserialize_delivery_outcomes<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ProductReleaseDeliveryOutcome>, D::Error> {
    let mut outcomes = Vec::<ProductReleaseDeliveryOutcome>::deserialize(deserializer)?;
    for (index, outcome) in outcomes.iter_mut().enumerate() {
        if outcome.sequence == 0 {
            outcome.sequence = u64::try_from(index).map_err(serde::de::Error::custom)? + 1;
        }
    }
    Ok(outcomes)
}
