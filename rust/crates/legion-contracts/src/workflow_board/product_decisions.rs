use super::release::ProductRequirementDecisionStatus;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDecisionProvenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_revisions: Option<ProductSettledDecisionRevisionHistory>,
    pub historical_only: bool,
    pub observation_boundary: String,
    pub record_count: u64,
    pub records_truncated: bool,
    pub truncated: bool,
    pub omitted_link_count: u64,
    pub omitted: Vec<String>,
    pub records: Vec<ProductDecisionProvenanceRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductDecisionProvenanceRecord {
    pub source_project_id: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub requirement_id: String,
    pub card_id: String,
    pub decision_id: String,
    pub status: ProductRequirementDecisionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_index: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductSettledDecisionRevisionHistory {
    pub schema_version: u32,
    pub record_count: u64,
    pub records_truncated: bool,
    pub omitted_record_count: u64,
    pub records: Vec<ProductSettledDecisionRevisionSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProductSettledDecisionRevisionStatus {
    Accepted,
    Withdrawn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductSettledDecisionRevisionSummary {
    pub source_project_id: String,
    pub baseline_id: String,
    pub baseline_digest: String,
    pub card_id: String,
    pub decision_id: String,
    pub proposal_id: String,
    pub source_revision: u64,
    pub status: ProductSettledDecisionRevisionStatus,
    pub previous_answer_digest: String,
    pub proposed_answer_digest: String,
    pub reason_digest: String,
    pub source_binding_digest: String,
    pub impact_digest: String,
    pub proposal_digest: String,
    pub proposed_by: String,
    pub proposed_at: String,
    pub settled_by: String,
    pub settled_at: String,
    #[serde(deserialize_with = "required_nullable_revision")]
    pub accepted_revision: Option<u64>,
    pub identity_digest: String,
}

fn required_nullable_revision<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(deserializer)
}
