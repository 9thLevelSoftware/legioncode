//! Project-level intent above workflow board cards.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use super::product_decisions::{
    ProductDecisionProvenance, ProductDecisionProvenanceRecord,
    ProductSettledDecisionRevisionHistory, ProductSettledDecisionRevisionStatus,
    ProductSettledDecisionRevisionSummary,
};
use crate::ids::ProjectId;

/// Product scope authored for a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductTargetContent {
    /// Product name.
    pub title: String,
    /// Intended purpose.
    pub purpose: String,
    /// Intended users.
    pub users: Vec<String>,
    /// User or business outcomes.
    pub outcomes: Vec<String>,
    /// Governing constraints.
    pub constraints: Vec<String>,
    /// Deliberate exclusions.
    pub exclusions: Vec<String>,
    /// Observable finish conditions.
    pub finish_conditions: Vec<String>,
    /// Accepted scope is expressed in capabilities.
    pub capabilities: Vec<ProductCapability>,
    /// User and system journeys across capabilities.
    pub journeys: Vec<ProductJourney>,
    /// Observable obligations.
    pub requirements: Vec<ProductRequirement>,
    /// Milestones grouping exact capabilities in this target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<ProductMilestone>,
}

/// One product milestone with a stable project-local ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductMilestone {
    /// Stable identity across revisions.
    pub id: String,
    /// User-facing milestone name.
    pub title: String,
    /// Capabilities included in this milestone.
    pub capability_ids: Vec<String>,
}

/// One target capability with a stable project-local ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductCapability {
    /// Stable identity across revisions.
    pub id: String,
    /// User-facing capability name.
    pub title: String,
    /// Observable outcome.
    pub outcome: String,
}

/// One user or system journey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductJourney {
    /// Stable identity across revisions.
    pub id: String,
    /// User-facing journey name.
    pub title: String,
    /// Actor initiating the journey.
    pub actor: String,
    /// Condition that starts the journey.
    pub trigger: String,
    /// Ordered steps.
    pub steps: Vec<String>,
    /// Observable successful outcome.
    pub successful_outcome: String,
    /// Failure and recovery paths.
    pub failure_paths: Vec<String>,
    /// Capabilities exercised by the journey.
    pub capability_ids: Vec<String>,
}

/// One observable obligation associated with a capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductRequirement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_release_exception: Option<bool>,
    /// Stable identity across revisions.
    pub id: String,
    /// Capability this requirement governs.
    pub capability_id: String,
    /// Required behavior or quality condition.
    pub statement: String,
    /// Observation that would establish satisfaction.
    pub expected_observation: String,
    /// Exact decisions related to this requirement, independent of verification evidence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decision_links: Vec<ProductRequirementDecisionLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductRequirementDecisionLink {
    pub card_id: String,
    pub decision_id: String,
}

/// Product authoring and decision commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProductTargetAction {
    /// Save a candidate revision.
    SaveDraft {
        /// Candidate target contents.
        target: ProductTargetContent,
    },
    /// Freeze a candidate for review.
    SubmitDraft {
        /// Exact candidate to review.
        baseline_id: String,
    },
    /// Accept the submitted candidate identified by its digest.
    AcceptBaseline {
        /// Exact candidate to accept.
        baseline_id: String,
        /// Digest seen in review.
        digest: String,
    },
    /// Replace a card's capability links.
    LinkCard {
        /// Card in the same project.
        card_id: String,
        /// Capabilities in the accepted baseline.
        capability_ids: Vec<String>,
    },
    /// Restore a validated portable bundle into a project without product intent.
    RestoreIntent {
        /// Versioned portable bundle from the product intent export.
        bundle: serde_json::Value,
    },
}

/// Project-scoped command envelope. Actor and session come from authentication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductTargetCommandInput {
    /// Stable client idempotency key.
    pub command_id: String,
    /// Project in the destination environment.
    pub project_id: ProjectId,
    /// Product projection revision observed by the client.
    pub expected_revision: u64,
    /// Accepted baseline observed by the client.
    pub expected_baseline_id: Option<String>,
    /// Requested transition.
    pub action: ProductTargetAction,
}

/// State of a candidate or accepted product target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductTargetStatus {
    /// Editable by saving a new revision.
    Draft,
    /// Candidate submitted for review.
    InReview,
    /// Accepted intent.
    Accepted,
}

/// Exact contents and provenance of a product revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductTargetRevision {
    /// Stable revision identity.
    pub baseline_id: String,
    /// Accepted baseline from which this revision was drafted.
    pub parent_baseline_id: Option<String>,
    /// Canonical intent manifest digest.
    pub digest: String,
    /// Current review status.
    pub status: ProductTargetStatus,
    /// Materialized target for inspection.
    pub target: ProductTargetContent,
    /// Authenticated acceptance actor.
    pub accepted_by: Option<String>,
    /// Time of acceptance.
    pub accepted_at: Option<String>,
}

/// Current change links for a capability, including capabilities with no links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductCapabilityCoverage {
    /// Capability in the accepted target.
    pub capability_id: String,
    /// Cards addressing the current capability revision.
    pub card_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductAcceptanceHistory {
    pub historical_only: bool,
    pub observation_boundary: String,
    pub omitted: Vec<String>,
    pub omitted_record_count: u64,
    pub record_count: u64,
    pub records_truncated: bool,
    pub records: Vec<ProductAcceptanceHistoryRecord>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductAcceptanceHistoryRecord {
    pub source_project_id: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub link_set_digest: String,
    pub card_id: String,
    pub plan_approval_id: String,
    pub plan_digest: String,
    pub spec_digest: String,
    pub criterion_id: String,
    pub event_id: String,
    pub record_digest: String,
    pub identity_digest: String,
    pub event: ProductAcceptanceHistoryEvent,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProductAcceptanceHistoryEvent {
    ProcedureObservation {
        procedure_digest: String,
    },
    MethodSelection {
        method_id: String,
        catalog_digest: String,
        method_digest: String,
    },
}

/// Product state scoped to one project's workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductTargetSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_adoption_history_summary: Option<ProductCliAdoptionHistorySummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance_history: Option<ProductAcceptanceHistory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_provenance: Option<ProductDecisionProvenance>,
    /// Owning project.
    pub project_id: String,
    /// Current optimistic concurrency revision.
    pub revision: u64,
    /// Accepted intent, when one exists.
    pub accepted: Option<ProductTargetRevision>,
    /// Candidate intent, when one exists.
    pub draft: Option<ProductTargetRevision>,
    /// Work links for every accepted capability.
    pub coverage: Vec<ProductCapabilityCoverage>,
    /// Project cards without a current capability link.
    pub legacy_card_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductCliAdoptionHistorySummary {
    pub historical_only: bool,
    pub observation_boundary: String,
    pub restored_authority: String,
    pub record_count: u64,
    pub card_count: u64,
    pub source_project_count: u64,
    pub unavailable_record_count: u64,
    pub omitted_record_count: u64,
    pub digest: String,
}

/// Distinguishable reasons a product command cannot be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductTargetErrorCode {
    /// The selected project no longer exists.
    ProjectNotFound,
    /// The client observed another project revision.
    RevisionConflict,
    /// The accepted baseline changed.
    BaselineConflict,
    /// The command ID was used for a different command.
    CommandConflict,
    /// The command contents are invalid.
    InvalidInput,
    /// The subject is not eligible for the requested transition.
    InvalidTransition,
    /// The card does not belong to the selected project.
    CardNotFound,
    /// The server could not process the request.
    InternalError,
}

/// Typed RPC rejection for product target requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct ProductTargetRequestError {
    #[serde(rename = "_tag")]
    tag: &'static str,
    /// Machine-readable rejection.
    pub code: ProductTargetErrorCode,
    /// User-facing rejection.
    pub message: String,
    /// Latest project revision, when relevant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<u64>,
    /// Latest accepted baseline, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_baseline_id: Option<String>,
}

impl ProductTargetRequestError {
    /// Constructs a rejection without recovery metadata.
    #[must_use]
    pub fn new(code: ProductTargetErrorCode, message: impl Into<String>) -> Self {
        Self {
            tag: "ProductTargetRequestError",
            code,
            message: message.into(),
            current_revision: None,
            current_baseline_id: None,
        }
    }
}
