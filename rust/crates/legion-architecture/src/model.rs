use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct AnalysisOptions {
    pub cache_dir: Option<PathBuf>,
    pub scope: Option<String>,
    pub max_files: usize,
    pub max_file_bytes: u64,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self {
            cache_dir: None,
            scope: None,
            max_files: 64_000,
            max_file_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceReference {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub name: String,
    pub path: Option<String>,
    pub language: Option<String>,
    pub symbol_kind: Option<String>,
    pub source: Option<SourceReference>,
    pub expandable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub kind: String,
    pub confidence: String,
    pub provenance: String,
    pub source_ref: Option<SourceReference>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisCoverage {
    pub files: usize,
    pub analyzed_files: usize,
    pub reused_files: usize,
    pub unsupported_files: usize,
    pub skipped_files: usize,
    pub unresolved_imports: usize,
    pub languages: Vec<String>,
    pub limited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureSnapshot {
    pub version: u32,
    pub source_revision: String,
    pub nodes: Vec<ArchitectureNode>,
    pub edges: Vec<ArchitectureEdge>,
    pub coverage: AnalysisCoverage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureImpact {
    pub source_revision: String,
    pub changed_node_ids: Vec<String>,
    pub affected_node_ids: Vec<String>,
    pub unresolved_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureComparison {
    pub baseline_revision: String,
    pub source_revision: String,
    pub added_nodes: Vec<ArchitectureNode>,
    pub modified_nodes: Vec<ArchitectureNode>,
    pub removed_nodes: Vec<ArchitectureNode>,
    pub added_edges: Vec<ArchitectureEdge>,
    pub modified_edges: Vec<ArchitectureEdge>,
    pub removed_edges: Vec<ArchitectureEdge>,
    pub impact: ArchitectureImpact,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisProgress {
    pub phase: String,
    pub completed: usize,
    pub total: usize,
}
