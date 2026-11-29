use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceSourceSubject {
    pub source_digest: String,
    pub assurance_manifest_digest: String,
    pub spec_manifest_digest: String,
    pub source_plan_path: String,
    pub source_plan_sha256: String,
    pub source_method_key: String,
    pub source_method_sha256: String,
    pub criterion_id: String,
    pub method_id: String,
    pub validator_id: String,
    pub asset_entry_id: String,
    pub asset_entry_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceBindInput {
    pub command_id: String,
    pub card_id: String,
    pub expected_revision: u64,
    pub expected_binding_digest: Option<String>,
    pub subject: WorkflowBoardComponentAssuranceSourceSubject,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceBinding {
    pub schema_version: String,
    pub binding_digest: String,
    pub input: WorkflowBoardComponentAssuranceBindInput,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub recorded_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceRunSubject {
    pub binding_digest: String,
    pub plan_approval_id: String,
    pub native_plan_digest: String,
    pub card_revision: u64,
    pub method_epoch: String,
    pub checkout_digest: String,
    pub packet_digest: String,
    pub source_snapshot_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceClaimInput {
    pub claim_id: String,
    pub command_id: String,
    pub card_id: String,
    pub subject: WorkflowBoardComponentAssuranceRunSubject,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardComponentAssurancePhase {
    Claimed,
    Settled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardComponentAssuranceVerdict {
    Passed,
    Failed,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceOutcome {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knowledge_inputs: Vec<super::WholeFileKnowledgeObservation>,
    pub result: WorkflowBoardComponentAssuranceVerdict,
    pub evidence_digest: Option<String>,
    pub note: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardComponentAssuranceReceipt {
    pub schema_version: String,
    pub input: WorkflowBoardComponentAssuranceClaimInput,
    pub phase: WorkflowBoardComponentAssurancePhase,
    pub outcome: Option<WorkflowBoardComponentAssuranceOutcome>,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub claimed_at: String,
    pub settled_at: Option<String>,
    pub receipt_digest: String,
}
