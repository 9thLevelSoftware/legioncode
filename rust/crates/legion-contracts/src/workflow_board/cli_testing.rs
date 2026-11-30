use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliTestingMethod {
    pub task_id: String,
    pub method: super::WorkflowBoardTaskTestingMethod,
    pub behavior: String,
    pub test_interface: String,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliTestingEvidenceBoundary {
    #[serde(rename = "declared_methodology")]
    DeclaredMethodology,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliTestingMethodPreview {
    pub methods: Vec<WorkflowBoardCliTestingMethod>,
    pub diagnostics: Vec<String>,
    pub evidence_boundary: WorkflowBoardCliTestingEvidenceBoundary,
}
