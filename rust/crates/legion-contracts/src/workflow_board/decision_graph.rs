use crate::ids::WorkflowCardId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionKind {
    Preference,
    Fact,
    Scope,
    Design,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionGraphNode {
    pub decision_id: String,
    pub kind: WorkflowDecisionKind,
    pub blocking: bool,
    pub prerequisite_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowDecisionGraphSchemaVersion {
    #[serde(rename = "legioncode-decisions/v1")]
    V1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionGraph {
    pub schema_version: WorkflowDecisionGraphSchemaVersion,
    pub nodes: Vec<WorkflowDecisionGraphNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardSetDecisionGraphInput {
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub graph: WorkflowDecisionGraph,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionGraphRecord {
    pub graph: WorkflowDecisionGraph,
    pub digest: String,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub recorded_at: String,
    pub card_revision: u64,
}
