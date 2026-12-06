use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssuranceSource {
    pub schema_version: WorkflowBoardCliAssuranceSourceSchema,
    pub source_digest: String,
    pub spec_id: String,
    pub records: Vec<WorkflowBoardCliAssuranceSourceRecord>,
    pub unavailable_count: usize,
    pub omitted_source_count: usize,
    pub omitted_sources_digest: Option<String>,
    pub digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliAssuranceSourceSchema {
    #[serde(rename = "legioncode-cli-assurance-source/v1")]
    V1,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliAssuranceSourceKind {
    Plan,
    Approval,
    Execution,
    CheckEvidence,
    AcceptanceMethod,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssuranceSourceRecord {
    pub key: String,
    pub source_path: String,
    pub source: Option<super::WorkflowBoardCliSourceInput>,
    pub source_pointer: String,
    pub source_spec_id: Option<String>,
    pub source_spec: Option<super::WorkflowBoardCliSourceInput>,
    pub kind: WorkflowBoardCliAssuranceSourceKind,
    pub schema_version: Option<String>,
    pub payload_digest: Option<String>,
    pub payload: Option<serde_json::Value>,
    pub validator_count: Option<usize>,
    pub validators: Vec<WorkflowBoardCliAssuranceValidatorSource>,
    pub methods: Vec<WorkflowBoardCliAssuranceMethodSource>,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssuranceValidatorSource {
    pub index: usize,
    pub id: Option<String>,
    pub extension_ref: Option<String>,
    pub extension_check_id: Option<String>,
    pub component_digest: Option<String>,
    pub input_unit_ids: Option<Vec<String>>,
    pub input_files: Option<Vec<String>>,
    pub acceptance_ids: Option<Vec<String>>,
    pub configuration: Option<serde_json::Value>,
    pub payload_digest: String,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAssuranceMethodSource {
    pub index: usize,
    pub id: Option<String>,
    pub validator_id: Option<String>,
    pub expected_observation: Option<String>,
    pub payload_digest: String,
    pub blockers: Vec<super::WorkflowBoardCliAdoptionBlocker>,
}
