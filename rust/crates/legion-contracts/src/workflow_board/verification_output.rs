use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerificationOutputSourceSubject {
    pub project_id: String,
    pub card_id: String,
    pub card_revision: i64,
    pub plan_approval_id: String,
    pub plan_digest: String,
    pub spec_digest: String,
    pub plan_mapping_digest: String,
    pub source_digest: String,
    pub plan_manifest_digest: String,
    pub source_spec_id: String,
    pub source_task_key: String,
    pub source_task_digest: String,
    pub source_refs: Vec<super::WorkflowBoardCliSourceInput>,
    pub task_id: String,
    pub check_id: String,
    pub command_index: usize,
    pub argv_digest: String,
    pub command_fingerprint: String,
    pub task_contract_digest: String,
    pub output_path: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerificationOutputFile {
    pub sha256: String,
    pub mode: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerificationOutputEvidenceInput {
    pub command_id: String,
    pub request_digest: String,
    pub exit_code: i64,
    pub stdout_digest: Option<String>,
    pub source: VerificationOutputSourceSubject,
    pub claim_id: String,
    pub receipt_id: String,
    pub checkout_digest: String,
    pub runner_digest: String,
    pub before_product_snapshot_digest: String,
    pub after_product_snapshot_digest: String,
    pub before_source_inputs_digest: String,
    pub after_source_inputs_digest: String,
    pub before_inventory_digest: String,
    pub after_inventory_digest: String,
    #[serde(deserialize_with = "required_before")]
    pub before: Option<VerificationOutputFile>,
    pub after: VerificationOutputFile,
    pub integrity: String,
    pub confidentiality: String,
    pub observed_boundary: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerificationOutputReceipt {
    pub schema_version: String,
    pub input: VerificationOutputEvidenceInput,
    pub claim_record_digest: String,
    pub recorded_at: String,
    pub receipt_digest: String,
}

fn required_before<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Option<VerificationOutputFile>, D::Error> {
    Option::deserialize(decoder)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardGetCliVerificationOutputInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub check_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRunCliVerificationOutputInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub check_id: String,
    pub command_id: String,
    pub expected_revision: u64,
    pub expected_source_subject_digest: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliVerificationOutputPreview {
    pub source: VerificationOutputSourceSubject,
    pub source_subject_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliVerificationOutputHistory {
    pub receipts: Vec<VerificationOutputReceipt>,
    pub truncated: bool,
}
