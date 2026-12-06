use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[path = "preparation_knowledge_paths.rs"]
mod knowledge_paths;
pub use knowledge_paths::is_valid_preparation_knowledge_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowBoardPreparationStage {
    Context,
    Requirements,
    UserExperience,
    FunctionalDesign,
    Architecture,
    NfrDesign,
    InfrastructureDesign,
    DeliveryHandoff,
}
impl WorkflowBoardPreparationStage {
    pub const ALL: [Self; 8] = [
        Self::Context,
        Self::Requirements,
        Self::UserExperience,
        Self::FunctionalDesign,
        Self::Architecture,
        Self::NfrDesign,
        Self::InfrastructureDesign,
        Self::DeliveryHandoff,
    ];
    #[must_use]
    pub const fn is_spec(self) -> bool {
        matches!(self, Self::Context | Self::Requirements)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardPreparationSchemaVersion {
    #[serde(rename = "legioncode-preparation/v1")]
    V1,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardPreparationApplicability {
    Required,
    NotApplicable,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationStageDecision {
    pub stage: WorkflowBoardPreparationStage,
    pub decision: WorkflowBoardPreparationApplicability,
    pub rationale: String,
    pub evidence_refs: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationArtifactRef {
    pub artifact_id: String,
    pub version: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationInput {
    pub path: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<WorkflowBoardPreparationArtifactRef>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationArtifact {
    pub id: String,
    pub version: u32,
    pub stage: WorkflowBoardPreparationStage,
    pub path: String,
    pub digest: String,
    pub inputs: Vec<WorkflowBoardPreparationInput>,
    pub fields: BTreeMap<String, String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationKnowledgeSource {
    pub path: String,
    pub digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPreparationObligations {
    pub schema_version: WorkflowBoardPreparationSchemaVersion,
    pub stage_decisions: Vec<WorkflowBoardPreparationStageDecision>,
    pub spec_artifacts: Vec<WorkflowBoardPreparationArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knowledge_sources: Vec<WorkflowBoardPreparationKnowledgeSource>,
    pub unresolved_decision_ids: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardPreparationGate {
    Spec,
    Plan,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardPreparationState {
    Unassessed,
    NotApplicable,
    NotDue,
    Missing,
    Current,
    Stale,
    Contradictory,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardPreparationDiagnostic {
    pub stage: WorkflowBoardPreparationStage,
    pub code: String,
    pub path: Option<String>,
    pub message: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardPreparationStageReadiness {
    pub stage: WorkflowBoardPreparationStage,
    pub state: WorkflowBoardPreparationState,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardPreparationReadiness {
    pub gate: WorkflowBoardPreparationGate,
    pub ready: bool,
    pub stages: Vec<WorkflowBoardPreparationStageReadiness>,
    pub diagnostics: Vec<WorkflowBoardPreparationDiagnostic>,
}
