use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliDesignAlternative {
    pub id: String,
    pub name: String,
    pub behavior: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_example: Option<String>,
    pub constraints: Vec<String>,
    pub failure_implications: Vec<String>,
    pub testing_approach: String,
    pub tradeoffs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliDesignComparison {
    pub id: String,
    pub decision_id: String,
    pub stage_id: String,
    pub alternatives: [WorkflowBoardCliDesignAlternative; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliComparisonHistory {
    pub source_path: String,
    pub source_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<WorkflowBoardCliDesignComparison>,
    pub source_document: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliComparisonAuthorityBoundary {
    #[serde(rename = "historical_source")]
    HistoricalSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliComparisonPreview {
    pub comparisons: Vec<WorkflowBoardCliDesignComparison>,
    pub history: Vec<WorkflowBoardCliComparisonHistory>,
    pub diagnostics: Vec<String>,
    pub history_truncated: bool,
    pub authority_boundary: WorkflowBoardCliComparisonAuthorityBoundary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardSelectCliComparisonOptionInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub comparison_id: String,
    pub option_id: String,
    pub rationale: String,
    pub expected_revision: u64,
    pub expected_mapping_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliComparisonSelection {
    pub comparison_id: String,
    pub option_id: String,
    pub rationale: String,
    pub resolution_revision: u64,
    pub recorded_by: String,
    pub recorded_at: String,
}
