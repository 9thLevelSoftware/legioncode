use super::WorkflowBoardIntakeSourceAssessment;
use crate::ids::{ProjectId, WorkflowCardId};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionProbeKind {
    IntakeSourceFreshness,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRunDecisionInvestigationProbeInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub decision_id: String,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_investigation_digest: String,
    pub kind: WorkflowDecisionProbeKind,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardGetDecisionInvestigationProbeStateInput {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub decision_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionProbeInvestigation {
    pub question: String,
    pub method: String,
    pub expected_observation: String,
    pub decision_criterion: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionInvestigationProbeReceipt {
    pub schema_version: u32,
    pub input: WorkflowBoardRunDecisionInvestigationProbeInput,
    pub investigation: WorkflowDecisionProbeInvestigation,
    pub assessment: WorkflowBoardIntakeSourceAssessment,
    pub revision: u64,
    pub measured_by: String,
    pub measured_at: String,
    pub receipt_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionProbeSourceFreshness {
    MeasuredAtReceipt,
    NotReassessed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionProbeBasisState {
    SameSubject,
    StaleSubject,
    UnavailableSubject,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionProbeStaleReason {
    CardRevisionChanged,
    InvestigationChanged,
    SpecChanged,
    ProjectRootChanged,
    DecisionResolved,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionInvestigationProbeView {
    pub receipt: WorkflowDecisionInvestigationProbeReceipt,
    pub source_freshness: WorkflowDecisionProbeSourceFreshness,
    pub basis_state: WorkflowDecisionProbeBasisState,
    pub stale_reasons: Vec<WorkflowDecisionProbeStaleReason>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRunDecisionInvestigationProbeResult {
    pub receipt: WorkflowDecisionInvestigationProbeReceipt,
    pub replayed: bool,
    pub source_freshness: WorkflowDecisionProbeSourceFreshness,
    pub basis_state: WorkflowDecisionProbeBasisState,
    pub stale_reasons: Vec<WorkflowDecisionProbeStaleReason>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardDecisionInvestigationProbeState {
    pub project_id: ProjectId,
    pub card_id: WorkflowCardId,
    pub decision_id: String,
    pub revision: u64,
    pub current_investigation_digest: Option<String>,
    pub receipts: Vec<WorkflowDecisionInvestigationProbeView>,
    pub truncated: bool,
}
