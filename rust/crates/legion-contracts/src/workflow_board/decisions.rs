//! Project decision queue and scoped delegation contracts.

use serde::{Deserialize, Serialize};

use super::{
    WorkflowBoardExplorationDecision, WorkflowBoardExplorationDecisionStatus, WorkflowBoardStage,
};
use crate::ids::{ProjectId, WorkflowCardId};

/// Human action over one exact, pending decision on an active Spec run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WorkflowDecisionDelegationAction {
    Grant {
        card_id: WorkflowCardId,
        decision_id: String,
        expected_revision: u64,
        expected_recommendation: String,
        stage_run_id: String,
        grantee_session_id: String,
        #[serde(default)]
        expires_at: Option<String>,
    },
    Revoke {
        card_id: WorkflowCardId,
        grant_id: String,
        grant_version: u64,
    },
}

/// An agent may consume only the already recorded recommendation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDelegatedDecisionInput {
    pub grant_id: String,
    pub grant_version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionDelegation {
    pub grant_id: String,
    pub grant_version: u64,
    pub card_id: WorkflowCardId,
    pub decision_id: String,
    pub card_revision: u64,
    pub frozen_answer: String,
    pub granted_by: String,
    pub grantor_session_id: String,
    pub grantee_subject: String,
    pub grantee_session_id: String,
    pub stage_run_id: String,
    pub thread_id: String,
    pub granted_at: String,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    pub consumed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionDelegationsInput {
    pub card_id: WorkflowCardId,
    #[serde(deserialize_with = "super::validators::deserialize_trimmed_non_empty")]
    pub stage_run_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionEligibleSession {
    pub session_id: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionDelegationStatus {
    Pending,
    Revoked,
    Used,
    Inactive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionDelegationEntry {
    pub grant: WorkflowDecisionDelegation,
    pub status: WorkflowDecisionDelegationStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionDelegations {
    pub card_id: WorkflowCardId,
    pub stage_run_id: String,
    pub thread_id: Option<String>,
    pub card_revision: u64,
    pub eligible_sessions: Vec<WorkflowDecisionEligibleSession>,
    pub sessions_truncated: bool,
    pub grants: Vec<WorkflowDecisionDelegationEntry>,
    pub grants_truncated: bool,
}

/// Stable continuation within one decision status, ordered by update time and identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardListDecisionsCursor {
    /// Update time of the last returned decision.
    #[serde(deserialize_with = "super::validators::deserialize_trimmed_non_empty")]
    pub updated_at: String,
    /// Last returned card.
    pub card_id: WorkflowCardId,
    /// Last returned card-local decision.
    #[serde(deserialize_with = "super::validators::deserialize_trimmed_non_empty")]
    pub decision_id: String,
}

/// Queue selection in the owning environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardListDecisionsInput {
    /// Selected project.
    pub project_id: ProjectId,
    /// Open decisions or accepted history.
    pub status: WorkflowBoardExplorationDecisionStatus,
    /// Optional continuation from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<WorkflowBoardListDecisionsCursor>,
}

/// Existing card decision with enough owning context to navigate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardProjectDecision {
    /// Owning card.
    pub card_id: WorkflowCardId,
    /// Current card title.
    pub card_title: String,
    /// Current card stage.
    pub stage: WorkflowBoardStage,
    /// Authoritative card-local decision.
    pub decision: WorkflowBoardExplorationDecision,
}

/// At most fifty decisions and a continuation when more remain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardListDecisionsResult {
    /// Selected decisions.
    pub decisions: Vec<WorkflowBoardProjectDecision>,
    /// Keyset continuation from the final returned decision.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<WorkflowBoardListDecisionsCursor>,
}
