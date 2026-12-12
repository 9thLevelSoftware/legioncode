use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use legion_architecture::{
    AnalysisOptions, ArchitectureImpact, ArchitectureNode, ArchitectureSnapshot,
};
use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workflow_board_repo::get_card_detail;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchitectureSnapshotInput {
    pub project_id: ProjectId,
    pub card_id: Option<WorkflowCardId>,
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchitectureImpactInput {
    pub project_id: ProjectId,
    pub card_id: Option<WorkflowCardId>,
    pub changed_paths: Vec<String>,
    pub baseline_revision: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureSnapshotResult {
    #[serde(flatten)]
    pub snapshot: ArchitectureSnapshot,
    pub workspace_root: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureImpactResult {
    #[serde(flatten)]
    pub impact: ArchitectureImpact,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<ArchitectureComparisonResult>,
    pub limited: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureComparisonResult {
    #[serde(flatten)]
    pub comparison: legion_architecture::ArchitectureComparison,
    pub limited: bool,
}

impl std::ops::Deref for ArchitectureSnapshotResult {
    type Target = ArchitectureSnapshot;
    fn deref(&self) -> &Self::Target {
        &self.snapshot
    }
}

impl std::ops::Deref for ArchitectureImpactResult {
    type Target = ArchitectureImpact;
    fn deref(&self) -> &Self::Target {
        &self.impact
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchitectureSourceInput {
    pub project_id: ProjectId,
    pub card_id: Option<WorkflowCardId>,
    pub node_id: String,
}

#[derive(Debug, Serialize)]
pub struct ArchitectureRequestError {
    #[serde(rename = "_tag")]
    tag: &'static str,
    pub code: &'static str,
    pub message: String,
}

impl ArchitectureRequestError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            tag: "ArchitectureRequestError",
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone)]
pub struct ArchitectureService {
    db: Arc<Mutex<Connection>>,
    cache_root: PathBuf,
}

impl ArchitectureService {
    #[must_use]
    pub fn new(db: Arc<Mutex<Connection>>, cache_root: PathBuf) -> Self {
        Self { db, cache_root }
    }

    pub fn refresh(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<ArchitectureSnapshotResult, ArchitectureRequestError> {
        self.projected_snapshot(input, true)
    }

    pub fn snapshot(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<ArchitectureSnapshotResult, ArchitectureRequestError> {
        self.projected_snapshot(input, false)
    }

    fn projected_snapshot(
        &self,
        input: &ArchitectureSnapshotInput,
        force: bool,
    ) -> Result<ArchitectureSnapshotResult, ArchitectureRequestError> {
        if let Some(scope) = &input.scope {
            validate_relative_path(scope)?;
        }
        let root = self.project_root(&input.project_id, input.card_id.as_ref())?;
        let workspace_root = root.to_string_lossy().to_string();
        let snapshot = cached_snapshot(&root, &self.analysis_options(&root), force)?;
        Ok(ArchitectureSnapshotResult {
            snapshot: crate::architecture_projection::project_snapshot(
                &snapshot,
                input.scope.as_deref(),
            )?,
            workspace_root,
        })
    }

    pub(crate) fn full_snapshot(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
        let root = self.project_root(&input.project_id, input.card_id.as_ref())?;
        cached_snapshot(&root, &self.analysis_options(&root), false)
    }

    fn analysis_options(&self, root: &std::path::Path) -> AnalysisOptions {
        let key = format!("{:x}", Sha256::digest(root.to_string_lossy().as_bytes()));
        AnalysisOptions {
            cache_dir: Some(self.cache_root.join(key)),
            ..AnalysisOptions::default()
        }
    }

    pub(crate) fn current_full_snapshot(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
        let root = self.project_root(&input.project_id, input.card_id.as_ref())?;
        cached_snapshot(&root, &self.analysis_options(&root), true)
    }

    pub fn impact(
        &self,
        input: &ArchitectureImpactInput,
    ) -> Result<ArchitectureImpactResult, ArchitectureRequestError> {
        if input.changed_paths.len() > 64_000 {
            return Err(ArchitectureRequestError::new(
                "invalid_input",
                "Too many changed paths.",
            ));
        }
        for path in &input.changed_paths {
            validate_relative_path(path)?;
        }
        let root = self.project_root(&input.project_id, input.card_id.as_ref())?;
        let options = self.analysis_options(&root);
        let snapshot = cached_snapshot(&root, &options, false)?;
        let mut comparison = if let Some(baseline) = &input.baseline_revision {
            Some(
                legion_architecture::compare_snapshot(&root, baseline, &snapshot, &options)
                    .map_err(|error| {
                        ArchitectureRequestError::new("analysis_failed", error.to_string())
                    })?,
            )
        } else {
            None
        };
        let impact = comparison.as_ref().map_or_else(
            || legion_architecture::impact(&snapshot, &input.changed_paths),
            |comparison| comparison.impact.clone(),
        );
        let mut impact = impact;
        let limited = impact.changed_node_ids.len() > 2_000
            || impact.affected_node_ids.len() > 2_000
            || impact.unresolved_paths.len() > 2_000;
        impact.changed_node_ids.truncate(2_000);
        impact.affected_node_ids.truncate(2_000);
        impact.unresolved_paths.truncate(2_000);
        let comparison = comparison.take().map(|mut comparison| {
            let mut remaining_nodes = 500;
            let mut remaining_edges = 2_000;
            let mut limited = false;
            for nodes in [
                &mut comparison.added_nodes,
                &mut comparison.modified_nodes,
                &mut comparison.removed_nodes,
            ] {
                limited |= nodes.len() > remaining_nodes;
                nodes.truncate(remaining_nodes);
                remaining_nodes -= nodes.len();
            }
            for edges in [
                &mut comparison.added_edges,
                &mut comparison.modified_edges,
                &mut comparison.removed_edges,
            ] {
                limited |= edges.len() > remaining_edges;
                edges.truncate(remaining_edges);
                remaining_edges -= edges.len();
            }
            comparison.impact = impact.clone();
            ArchitectureComparisonResult {
                comparison,
                limited,
            }
        });
        Ok(ArchitectureImpactResult {
            impact,
            comparison,
            limited,
        })
    }

    pub fn source(
        &self,
        input: &ArchitectureSourceInput,
    ) -> Result<Option<ArchitectureNode>, ArchitectureRequestError> {
        if input.node_id.trim().is_empty() || input.node_id.len() > 16_384 {
            return Err(ArchitectureRequestError::new(
                "invalid_input",
                "Invalid architecture node.",
            ));
        }
        let snapshot = self.full_snapshot(&ArchitectureSnapshotInput {
            project_id: input.project_id.clone(),
            card_id: input.card_id.clone(),
            scope: None,
        })?;
        Ok(legion_architecture::lookup(&snapshot, &input.node_id))
    }

    pub(crate) fn project_root(
        &self,
        project_id: &ProjectId,
        card_id: Option<&WorkflowCardId>,
    ) -> Result<PathBuf, ArchitectureRequestError> {
        let workspace_root = {
            let db = self.db.lock().map_err(|error| {
                ArchitectureRequestError::new("internal_error", error.to_string())
            })?;
            let project = find_project_by_id_or_workspace(&*db, project_id.as_str())
                .map_err(|error| {
                    ArchitectureRequestError::new("internal_error", error.to_string())
                })?
                .filter(|project| project.id == project_id.as_str())
                .ok_or_else(|| {
                    ArchitectureRequestError::new(
                        "project_not_found",
                        "The project is unavailable.",
                    )
                })?;
            if let Some(card_id) = card_id {
                let detail = get_card_detail(&db, card_id.as_str()).map_err(|_| {
                    ArchitectureRequestError::new(
                        "invalid_input",
                        "The feature is unavailable in this project.",
                    )
                })?;
                if detail.card.project_id != project.id {
                    return Err(ArchitectureRequestError::new(
                        "invalid_input",
                        "The feature is unavailable in this project.",
                    ));
                }
                crate::workflow_board_fs::resolve_card_workspace_root(&db, &detail.card).map_err(
                    |error| ArchitectureRequestError::new("analysis_failed", error.to_string()),
                )?
            } else {
                PathBuf::from(project.workspace_root)
            }
        };
        let root = workspace_root
            .canonicalize()
            .map_err(|error| ArchitectureRequestError::new("analysis_failed", error.to_string()))?;
        if !root.is_dir() {
            return Err(ArchitectureRequestError::new(
                "analysis_failed",
                "The project directory is unavailable.",
            ));
        }
        Ok(root)
    }
}

fn validate_relative_path(path: &str) -> Result<(), ArchitectureRequestError> {
    if path.trim().is_empty()
        || path.len() > 16_384
        || path.contains(['\0', '\\', ':'])
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(ArchitectureRequestError::new(
            "invalid_input",
            "Expected a relative project path.",
        ));
    }
    Ok(())
}

struct CachedSnapshot {
    snapshot: Arc<ArchitectureSnapshot>,
    captured: Instant,
}

fn cached_snapshot(
    root: &Path,
    options: &AnalysisOptions,
    force: bool,
) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
    type SnapshotCache = BTreeMap<(PathBuf, Option<PathBuf>), CachedSnapshot>;
    static SNAPSHOTS: OnceLock<Mutex<SnapshotCache>> = OnceLock::new();
    let key = (root.to_path_buf(), options.cache_dir.clone());
    let mut snapshots = SNAPSHOTS
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    if !force
        && let Some(cached) = snapshots.get(&key)
        && cached.captured.elapsed() < Duration::from_secs(30)
    {
        return Ok(Arc::clone(&cached.snapshot));
    }
    let snapshot = Arc::new(
        legion_architecture::analyze(root, options)
            .map_err(|error| ArchitectureRequestError::new("analysis_failed", error.to_string()))?,
    );
    if snapshots.len() >= 4
        && !snapshots.contains_key(&key)
        && let Some(oldest) = snapshots
            .iter()
            .min_by_key(|(_, value)| value.captured)
            .map(|(key, _)| key.clone())
    {
        snapshots.remove(&oldest);
    }
    snapshots.insert(
        key,
        CachedSnapshot {
            snapshot: Arc::clone(&snapshot),
            captured: Instant::now(),
        },
    );
    Ok(snapshot)
}
