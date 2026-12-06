use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowBoardCliStrategyKind {
    Outcomes,
    RiskFirst,
    ExpandContract,
    Custom,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowBoardCliStrategyGranularity {
    Coarse,
    Balanced,
    Fine,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliStrategyOutcome {
    pub id: String,
    pub statement: String,
    pub acceptance_ids: Vec<String>,
    pub task_ids: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliStrategyRisk {
    pub uncertainty: String,
    pub probe_task_id: String,
    pub dependent_task_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_exit_criterion: Option<super::WorkflowBoardProbeExitCriterion>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliStrategyMigration {
    pub compatibility: String,
    pub transition: String,
    pub retirement_task_ids: Vec<String>,
    pub prerequisites: Vec<super::WorkflowBoardCliImportPreparationInput>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliPlanningStrategy {
    pub kind: WorkflowBoardCliStrategyKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granularity: Option<WorkflowBoardCliStrategyGranularity>,
    pub outcomes: Vec<WorkflowBoardCliStrategyOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<WorkflowBoardCliStrategyRisk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<WorkflowBoardCliStrategyMigration>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliStrategyInputStatus {
    Matches,
    Mismatch,
    Unavailable,
    Invalid,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliStrategyInputObservation {
    pub path: String,
    pub expected_digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_digest: Option<String>,
    pub status: WorkflowBoardCliStrategyInputStatus,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliStrategyProposalBoundary {
    ProposalOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliNativePlanStrategyProposal {
    pub strategy: super::WorkflowBoardPlanningStrategy,
    pub strategy_rationale: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granularity: Option<super::WorkflowBoardTaskGranularity>,
    pub strategy_metadata: super::WorkflowBoardStrategyMetadata,
    pub authority_boundary: WorkflowBoardCliStrategyProposalBoundary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliStrategyPreview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_plan_strategy_proposal: Option<WorkflowBoardCliNativePlanStrategyProposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<WorkflowBoardCliPlanningStrategy>,
    pub diagnostics: Vec<String>,
    pub prerequisites: Vec<WorkflowBoardCliStrategyInputObservation>,
    pub prerequisites_truncated: bool,
}
