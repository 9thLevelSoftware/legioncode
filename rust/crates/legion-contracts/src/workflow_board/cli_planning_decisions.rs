use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliPlanningDecisionPreview {
    pub authority: WorkflowBoardCliPlanningAuthority,
    pub structurally_valid: bool,
    pub sources: Vec<WorkflowBoardCliPlanningSource>,
    pub selected_decisions: Vec<WorkflowBoardCliDiscussDecision>,
    pub canonical_decisions: Vec<WorkflowBoardCliDiscussDecision>,
    pub unresolved_blocking_ids: Vec<String>,
    pub diagnostics: Vec<WorkflowBoardCliPlanningDiagnostic>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliPlanningAuthority {
    UnverifiedSource,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliPlanningSourceRole {
    SelectedSpec,
    CanonicalDiscuss,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliPlanningSource {
    pub path: String,
    pub digest: String,
    pub role: WorkflowBoardCliPlanningSourceRole,
    pub unparsed_decisions: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliPlanningDiagnostic {
    pub code: String,
    pub decision_ids: Vec<String>,
    pub message: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliDiscussDecision {
    pub id: String,
    pub statement: String,
    pub status: WorkflowBoardCliDiscussDecisionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planning: Option<WorkflowBoardCliPlanningDecision>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliDiscussDecisionStatus {
    Proposed,
    Accepted,
    Rejected,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanningDecision {
    pub id: String,
    pub name: String,
    pub question: String,
    pub kind: WorkflowBoardCliPlanningDecisionKind,
    pub blocking: bool,
    pub prerequisite_ids: Vec<String>,
    pub evidence: Vec<WorkflowBoardCliPlanningEvidence>,
    pub options: Vec<WorkflowBoardCliPlanningOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<WorkflowBoardCliPlanningResolution>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliPlanningDecisionKind {
    Preference,
    Fact,
    Scope,
    Design,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanningEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub kind: WorkflowBoardCliPlanningEvidenceKind,
    pub statement: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliPlanningEvidenceKind {
    Observation,
    Assumption,
    UserReport,
    VerifiedExecution,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanningOption {
    pub id: String,
    pub label: String,
    pub consequence: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanningResolution {
    pub disposition: WorkflowBoardCliPlanningDisposition,
    pub response: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_option_id: Option<String>,
    pub resolved_at: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliPlanningDisposition {
    Answered,
    Deferred,
    OutOfScope,
}
