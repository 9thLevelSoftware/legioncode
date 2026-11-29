use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreviewDecisionRevisionInput {
    pub project_id: String,
    pub card_id: String,
    pub decision_id: String,
    pub proposed_answer: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionRevisionAffectedWork {
    pub card_id: String,
    pub revision: u64,
    pub plan_digest: Option<String>,
    pub approval_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionRevisionSubject {
    pub schema_version: u32,
    pub project_id: String,
    pub card_id: String,
    pub decision_id: String,
    pub expected_revision: u64,
    pub accepted_baseline_id: String,
    pub accepted_baseline_digest: String,
    pub previous_answer: String,
    pub proposed_answer: String,
    pub reason: String,
    pub source_binding_digest: String,
    pub affected_work: Vec<WorkflowDecisionRevisionAffectedWork>,
    pub impact_digest: String,
    pub proposal_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardProposeDecisionRevisionInput {
    pub command_id: String,
    pub subject: WorkflowDecisionRevisionSubject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardSettleDecisionRevisionInput {
    pub project_id: String,
    pub card_id: String,
    pub proposal_id: String,
    pub expected_proposal_digest: String,
    pub command_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardDecisionRevisionHistoryInput {
    pub project_id: String,
    pub card_id: String,
    pub decision_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionRevisionStatus {
    Pending,
    Accepted,
    Withdrawn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionRevisionReceipt {
    pub proposal_id: String,
    pub subject: WorkflowDecisionRevisionSubject,
    pub status: WorkflowDecisionRevisionStatus,
    pub proposed_by: String,
    pub proposed_at: String,
    pub settled_by: Option<String>,
    pub settled_at: Option<String>,
    pub accepted_revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardDecisionRevisionHistory {
    pub receipts: Vec<WorkflowDecisionRevisionReceipt>,
    pub truncated: bool,
    pub requires_impact_review: bool,
}
