use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssistanceCursor {
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    pub round: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssistanceSession {
    pub schema_version: String,
    pub session_id: String,
    pub spec_id: Option<String>,
    pub guidance: super::WorkflowBoardAssistanceMode,
    pub paused: bool,
    pub cursor: WorkflowBoardCliAssistanceCursor,
    pub decision_ids: Vec<String>,
    pub comparison_ids: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliAssistanceAssociation {
    SelectedSpec,
    OtherSpec,
    Unallocated,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAssistanceRecord {
    pub source_path: String,
    pub source_digest: Option<String>,
    pub source_text: Option<String>,
    pub source_document: Option<serde_json::Value>,
    pub session: Option<WorkflowBoardCliAssistanceSession>,
    pub association: WorkflowBoardCliAssistanceAssociation,
    pub native_guidance_proposal: Option<super::WorkflowBoardAssistanceMode>,
    pub diagnostics: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAssistanceHistory {
    pub schema_version: String,
    pub historical_only: bool,
    pub restored_authority: String,
    pub records: Vec<WorkflowBoardCliAssistanceRecord>,
    pub truncated: bool,
    pub compatibility_blockers: Vec<String>,
}
