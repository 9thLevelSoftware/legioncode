use super::objective::{
    ExecutionObjective, ExecutionObjectiveStatus, ObjectiveAcceptedChange, ObjectiveReviewInput,
    ObjectiveVerificationInput,
};
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionObjectiveCommandInput {
    pub project_id: ProjectId,
    pub action: ExecutionObjectiveAction,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ExecutionObjectiveAction {
    BindReleaseChecks {
        objective_id: String,
        expected_revision: u64,
        expected_release_revision: u64,
        candidate_id: String,
        candidate_digest: String,
        criterion_ids: Vec<String>,
    },
    BindReleaseIntegration {
        objective_id: String,
        expected_revision: u64,
        expected_release_revision: u64,
        candidate_id: String,
        candidate_digest: String,
    },
    Authorize {
        objective_id: String,
        card_ids: Vec<String>,
        max_dispatches: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        verification: Option<ObjectiveVerificationInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review: Option<ObjectiveReviewInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reviews: Option<Vec<ObjectiveReviewInput>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_for_change_acceptance: Option<bool>,
    },
    SetStatus {
        objective_id: String,
        expected_revision: u64,
        status: ExecutionObjectiveRequestedStatus,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionObjectiveRequestedStatus {
    Running,
    Paused,
    Cancelled,
}
impl From<ExecutionObjectiveRequestedStatus> for ExecutionObjectiveStatus {
    fn from(value: ExecutionObjectiveRequestedStatus) -> Self {
        match value {
            ExecutionObjectiveRequestedStatus::Running => Self::Running,
            ExecutionObjectiveRequestedStatus::Paused => Self::Paused,
            ExecutionObjectiveRequestedStatus::Cancelled => Self::Cancelled,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveProjection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_checks: Option<ExecutionObjectiveReleaseChecksProjection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_integration: Option<ExecutionObjectiveReleaseIntegrationProjection>,
    pub project_id: String,
    pub objective_id: String,
    pub environment_id: String,
    pub baseline_id: Option<String>,
    pub actor: String,
    pub tasks: Vec<ExecutionObjectiveTaskProjection>,
    pub max_dispatches: u32,
    pub revision: u64,
    pub status: ExecutionObjectiveStatus,
    pub blocker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ExecutionObjectiveVerificationProjection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ExecutionObjectiveReviewProjection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_reviews: Vec<ExecutionObjectiveReviewProjection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completed_reviews: Vec<ExecutionObjectiveReviewProjection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for_change_acceptance: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_changes: Vec<ObjectiveAcceptedChange>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveReleaseChecksProjection {
    #[serde(default)]
    pub can_reauthorize: bool,
    pub candidate_id: String,
    pub candidate_digest: String,
    pub source_identity: String,
    pub integration_observation_id: String,
    pub criterion_ids: Vec<String>,
    pub cursor: usize,
    pub targets: Vec<ExecutionObjectiveReleaseCheckProjection>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveReleaseCheckProjection {
    pub criterion_id: String,
    pub phase: String,
    pub receipt_id: Option<String>,
    pub observation_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveReleaseIntegrationProjection {
    pub candidate_id: String,
    pub candidate_digest: String,
    pub source_identity: String,
    pub receipt_ids: Vec<String>,
    pub phase: String,
    pub observation_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveReviewProjection {
    pub card_id: String,
    pub approval_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveVerificationProjection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
    pub card_id: String,
    pub check_id: String,
    pub approval_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObjectiveTaskProjection {
    pub card_id: String,
    pub task_id: String,
    pub contract_digest: String,
    pub approval_id: String,
}
impl From<ExecutionObjective> for ExecutionObjectiveProjection {
    fn from(value: ExecutionObjective) -> Self {
        Self {
            release_checks: value.release_checks.map(|gate| {
                ExecutionObjectiveReleaseChecksProjection {
                    can_reauthorize: false,
                    candidate_id: gate.candidate_id,
                    candidate_digest: gate.candidate_digest,
                    source_identity: gate.source_identity,
                    integration_observation_id: gate.integration_observation_id,
                    criterion_ids: gate
                        .targets
                        .iter()
                        .map(|target| target.input.criterion_id.clone())
                        .collect(),
                    cursor: gate.cursor,
                    targets: gate
                        .targets
                        .into_iter()
                        .map(|target| ExecutionObjectiveReleaseCheckProjection {
                            criterion_id: target.input.criterion_id,
                            phase: if target.observation_id.is_some() {
                                "recorded"
                            } else {
                                "pending"
                            }
                            .into(),
                            receipt_id: target.receipt_id,
                            observation_id: target.observation_id,
                        })
                        .collect(),
                }
            }),
            release_integration: value.release_integration.and_then(|gate| {
                let super::release::ProductReleaseAction::RecordObservation {
                    candidate_id,
                    candidate_digest,
                    observation,
                } = gate.command.action
                else {
                    return None;
                };
                Some(ExecutionObjectiveReleaseIntegrationProjection {
                    candidate_id,
                    candidate_digest,
                    source_identity: observation.source_identity,
                    receipt_ids: observation.integrated_receipt_ids,
                    phase: if gate.observation_id.is_some() {
                        "recorded"
                    } else {
                        "pending"
                    }
                    .into(),
                    observation_id: gate.observation_id,
                })
            }),
            project_id: value.project_id,
            wait_for_change_acceptance: value.wait_for_change_acceptance,
            accepted_changes: value.accepted_changes,
            objective_id: value.objective_id,
            environment_id: value.environment_id,
            baseline_id: value.baseline_id,
            actor: value.actor,
            tasks: value
                .tasks
                .into_iter()
                .map(|task| ExecutionObjectiveTaskProjection {
                    card_id: task.card_id,
                    task_id: task.task_id,
                    contract_digest: task.contract_digest,
                    approval_id: task.approval_id,
                })
                .collect(),
            max_dispatches: value.max_dispatches,
            revision: value.revision,
            status: value.status,
            blocker: value.blocker,
            pending_reviews: value.pending_reviews.into_iter().map(Into::into).collect(),
            completed_reviews: value
                .completed_reviews
                .into_iter()
                .map(Into::into)
                .collect(),
            review: value
                .review
                .map(|review| ExecutionObjectiveReviewProjection {
                    card_id: review.card_id,
                    approval_id: review.approval_id,
                    review_id: review.review_id,
                }),
            verification: value
                .verification
                .map(|gate| ExecutionObjectiveVerificationProjection {
                    automatic: gate.automatic,
                    card_id: gate.card_id,
                    check_id: gate.check_id,
                    approval_id: gate.approval_id,
                    receipt_id: gate.receipt_id,
                }),
        }
    }
}

impl From<super::objective::ObjectiveReview> for ExecutionObjectiveReviewProjection {
    fn from(review: super::objective::ObjectiveReview) -> Self {
        Self {
            card_id: review.card_id,
            approval_id: review.approval_id,
            review_id: review.review_id,
        }
    }
}
