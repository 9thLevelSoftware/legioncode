use serde::{Deserialize, Serialize};

use super::{
    WorkflowBoardCliImportPreparationInput, WorkflowBoardPreparationArtifact,
    WorkflowBoardPreparationObligations, WorkflowBoardPreparationReadiness,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliPreparationProposalSource {
    pub path: String,
    pub digest: String,
    pub schema_version: String,
    pub assessment_schema_version: String,
    pub policy_version: u32,
    pub spec_id: String,
    pub input_fingerprint: String,
    pub predecessor_spec_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliPreparationMappingDiagnostic {
    pub field: String,
    pub code: String,
    pub message: String,
}

/// Draft native payloads and source authority retained for an explicit adoption decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliNativePreparationProposal {
    pub source: WorkflowBoardCliPreparationProposalSource,
    /// CLI artifacts have no durable IDs or versions; these are proposed initial native subjects.
    pub artifact_identity_rule: String,
    pub spec_preparation_obligations: Option<WorkflowBoardPreparationObligations>,
    pub plan_preparation_artifacts: Vec<WorkflowBoardPreparationArtifact>,
    pub spec_readiness: Option<WorkflowBoardPreparationReadiness>,
    pub plan_readiness: Option<WorkflowBoardPreparationReadiness>,
    pub knowledge_sources: Vec<WorkflowBoardCliImportPreparationInput>,
    pub diagnostics: Vec<WorkflowBoardCliPreparationMappingDiagnostic>,
    pub requires_native_approval: bool,
}
