use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSpecObligations {
    pub schema_version: WorkflowBoardCliSpecObligationsSchema,
    pub source_digest: String,
    pub proposal_digest: String,
    pub spec_id: String,
    pub selected_spec: Option<super::WorkflowBoardCliSourceInput>,
    pub obligations: Vec<WorkflowBoardCliSourceObligation>,
    pub unavailable_count: usize,
    pub digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliSourceObligationKind {
    Assessment,
    AssessmentLineage,
    Applicability,
    Artifact,
    Criterion,
    Decision,
    DecisionUnknown,
    DecisionReference,
    KnowledgeInput,
    SourceExtension,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSpecLineage {
    pub specs: Vec<WorkflowBoardCliSpecLineageNode>,
    pub blocker: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSpecLineageNode {
    pub spec_id: String,
    pub spec: super::WorkflowBoardCliSourceInput,
    pub predecessor_spec_id: Option<String>,
    pub preparation: Option<super::WorkflowBoardCliSourceInput>,
    pub original_input_fingerprint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliSourceObligation {
    pub kind: WorkflowBoardCliSourceObligationKind,
    pub key: String,
    pub digest: String,
    pub source_refs: Vec<super::WorkflowBoardCliSourceInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliSpecObligationsSchema {
    #[serde(rename = "legioncode-cli-spec-obligations/v1")]
    V1,
}
