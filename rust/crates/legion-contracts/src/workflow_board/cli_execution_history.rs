use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliHistoricalExecutionEvidence {
    pub source: Option<super::WorkflowBoardCliSourceInput>,
    pub schema_version: Option<String>,
    pub spec_id: Option<String>,
    pub approval_id: Option<String>,
    pub plan_fingerprint: Option<String>,
    pub product_fingerprint: Option<String>,
    pub environment_fingerprint: Option<String>,
    pub document_status: Option<String>,
    pub updated_at: Option<String>,
    pub executed_at: Option<String>,
    pub completed_task_ids: Option<Vec<String>>,
    pub commands: Vec<WorkflowBoardCliHistoricalIntegrationCommand>,
    pub omitted_command_count: usize,
    pub omitted_commands_digest: Option<String>,
    pub diagnostics: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliHistoricalIntegrationCommand {
    pub index: usize,
    pub source_value_digest: String,
    pub command: Option<String>,
    pub ok: Option<bool>,
    pub started: Option<bool>,
    pub status: Option<i64>,
    pub timed_out: Option<bool>,
    pub error: Option<String>,
    pub trust_tier: Option<String>,
    pub trust_tier_note: Option<String>,
    pub log: Option<WorkflowBoardCliHistoricalLogReference>,
    pub diagnostics: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliHistoricalLogReference {
    pub path: String,
    pub presence: WorkflowBoardCliHistoricalLogPresence,
    pub content_captured: bool,
    pub diagnostic: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliHistoricalLogPresence {
    Present,
    Missing,
    Unavailable,
}
