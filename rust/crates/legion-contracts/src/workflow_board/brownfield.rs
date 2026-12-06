use super::WorkflowBoardSourceInputDigest;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBrownfieldInput {
    pub observations: Vec<WorkflowBoardBrownfieldObservation>,
    pub preservation: Vec<WorkflowBoardBrownfieldPreservation>,
    pub intended_changes: Vec<WorkflowBoardBrownfieldChange>,
    pub uncertainties: Vec<WorkflowBoardBrownfieldUncertainty>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBrownfieldObservation {
    pub id: String,
    pub statement: String,
    pub source_paths: Vec<String>,
    pub limitations: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBrownfieldPreservation {
    pub id: String,
    pub statement: String,
    pub observation_ids: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBrownfieldChange {
    pub id: String,
    pub statement: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardBrownfieldUncertainty {
    pub id: String,
    pub question: String,
    pub investigation: String,
    pub owner: String,
    pub revisit_when: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardBrownfieldContext {
    #[serde(flatten)]
    pub content: WorkflowBoardBrownfieldInput,
    pub sources: Vec<WorkflowBoardSourceInputDigest>,
}
