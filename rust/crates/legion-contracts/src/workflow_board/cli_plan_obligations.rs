use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanObligations {
    pub schema_version: WorkflowBoardCliPlanObligationsSchema,
    pub source_digest: String,
    pub proposal_digest: String,
    pub spec_id: String,
    pub selected_spec: Option<super::WorkflowBoardCliSourceInput>,
    pub obligations: Vec<WorkflowBoardCliPlanSourceObligation>,
    pub unavailable_count: usize,
    pub digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowBoardCliPlanSourceObligationKind {
    Task,
    TaskOwnership,
    TaskHierarchy,
    TaskContract,
    TestingIntent,
    Strategy,
    Granularity,
    StrategyPrerequisite,
    AcceptanceMethod,
    Artifact,
    ArtifactInput,
    Applicability,
    SourceExtension,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanSourceObligation {
    pub kind: WorkflowBoardCliPlanSourceObligationKind,
    pub key: String,
    pub digest: String,
    pub source_refs: Vec<super::WorkflowBoardCliSourceInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliPlanObligationsSchema {
    #[serde(rename = "legioncode-cli-plan-obligations/v1")]
    V1,
}
