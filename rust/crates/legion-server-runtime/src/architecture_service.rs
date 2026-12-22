use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use legion_architecture::{
    AnalysisOptions, ArchitectureEdge, ArchitectureImpact, ArchitectureNode, ArchitectureSnapshot,
};
use legion_contracts::ids::{ProjectId, ThreadId, WorkflowCardId};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workflow_board_repo::get_card_detail;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchitectureSnapshotInput {
    pub project_id: ProjectId,
    pub card_id: Option<WorkflowCardId>,
    /// Reads the thread's own folder, which is its worktree when it has one.
    pub thread_id: Option<ThreadId>,
    pub scope: Option<String>,
    /// Leaves out edges for callers that draw containment from `parent_id`.
    #[serde(default)]
    pub nodes_only: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchitectureImportsInput {
    pub project_id: ProjectId,
    pub thread_id: Option<ThreadId>,
    pub node_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectureImportsResult {
    pub edges: Vec<ArchitectureEdge>,
    pub limited: bool,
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
    cancellation: Option<Arc<AtomicBool>>,
}

impl ArchitectureService {
    #[must_use]
    pub fn new(db: Arc<Mutex<Connection>>, cache_root: PathBuf) -> Self {
        Self {
            db,
            cache_root,
            cancellation: None,
        }
    }

    pub(crate) fn with_cancellation(mut self, cancellation: Arc<AtomicBool>) -> Self {
        self.cancellation = Some(cancellation);
        self
    }

    pub(crate) fn current_root_snapshot(
        &self,
        root: &Path,
    ) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
        cached_snapshot_cancellable(
            root,
            &self.analysis_options(root),
            true,
            self.cancellation.as_deref(),
        )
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
        let root = self.snapshot_root(input)?;
        let workspace_root = root.to_string_lossy().to_string();
        let reuse_last_scan = input.thread_id.is_some() || input.nodes_only;
        let snapshot = self.read_snapshot(&root, reuse_last_scan, force)?;
        Ok(ArchitectureSnapshotResult {
            snapshot: crate::architecture_projection::project_snapshot(
                &snapshot,
                input.scope.as_deref(),
                input.nodes_only,
            )?,
            workspace_root,
        })
    }

    pub(crate) fn full_snapshot(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
        let root = self.snapshot_root(input)?;
        self.read_snapshot(&root, input.thread_id.is_some(), false)
    }

    fn read_snapshot(
        &self,
        root: &Path,
        reuse_last_scan: bool,
        force: bool,
    ) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
        let options = self.analysis_options(root);
        // A large repository takes seconds to rescan, so opening a folder on the code map reads
        // the last scan; the map refreshes explicitly when a turn ends.
        if !force
            && reuse_last_scan
            && let Some(snapshot) = latest_snapshot(root, &options)?
        {
            return Ok(snapshot);
        }
        cached_snapshot(root, &options, force)
    }

    fn analysis_options(&self, root: &std::path::Path) -> AnalysisOptions {
        let key = format!("{:x}", Sha256::digest(root.to_string_lossy().as_bytes()));
        AnalysisOptions {
            cache_dir: Some(self.cache_root.join(key)),
            ..AnalysisOptions::default()
        }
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
        validate_node_id(&input.node_id)?;
        let snapshot = self.full_snapshot(&ArchitectureSnapshotInput {
            project_id: input.project_id.clone(),
            card_id: input.card_id.clone(),
            thread_id: None,
            scope: None,
            nodes_only: false,
        })?;
        Ok(legion_architecture::lookup(&snapshot, &input.node_id))
    }

    /// Resolved imports crossing the edge of one file or folder, with their real endpoints.
    pub fn imports(
        &self,
        input: &ArchitectureImportsInput,
    ) -> Result<ArchitectureImportsResult, ArchitectureRequestError> {
        validate_node_id(&input.node_id)?;
        let root = match &input.thread_id {
            Some(thread_id) => self.thread_root(&input.project_id, thread_id)?,
            None => self.project_root(&input.project_id, None)?,
        };
        let snapshot = self.read_snapshot(&root, true, false)?;
        Ok(crate::architecture_projection::node_imports(
            &snapshot,
            &input.node_id,
        ))
    }

    fn snapshot_root(
        &self,
        input: &ArchitectureSnapshotInput,
    ) -> Result<PathBuf, ArchitectureRequestError> {
        match (&input.thread_id, &input.card_id) {
            (Some(_), Some(_)) => Err(ArchitectureRequestError::new(
                "invalid_input",
                "Choose a thread or a feature, not both.",
            )),
            (Some(thread_id), None) => self.thread_root(&input.project_id, thread_id),
            (None, card_id) => self.project_root(&input.project_id, card_id.as_ref()),
        }
    }

    fn thread_root(
        &self,
        project_id: &ProjectId,
        thread_id: &ThreadId,
    ) -> Result<PathBuf, ArchitectureRequestError> {
        let project_root = self.project_root(project_id, None)?;
        let worktree = {
            let db = self.db.lock().map_err(|error| {
                ArchitectureRequestError::new("internal_error", error.to_string())
            })?;
            db.query_row(
                "SELECT json_extract(payload_json, '$.worktreePath')
                 FROM orchestration_v2_projection_threads
                 WHERE thread_id = ?1 AND project_id = ?2 AND deleted_at IS NULL",
                [thread_id.as_str(), project_id.as_str()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?
            .ok_or_else(|| {
                ArchitectureRequestError::new(
                    "invalid_input",
                    "The thread is unavailable in this project.",
                )
            })?
        };
        match worktree.as_deref().map(str::trim) {
            Some(path) if !path.is_empty() => canonical_directory(Path::new(path)),
            _ => Ok(project_root),
        }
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
        canonical_directory(&workspace_root)
    }
}

fn canonical_directory(path: &Path) -> Result<PathBuf, ArchitectureRequestError> {
    let root = path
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

fn validate_node_id(node_id: &str) -> Result<(), ArchitectureRequestError> {
    if node_id.trim().is_empty() || node_id.len() > 16_384 {
        return Err(ArchitectureRequestError::new(
            "invalid_input",
            "Invalid architecture node.",
        ));
    }
    Ok(())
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

type SnapshotKey = (PathBuf, Option<PathBuf>);
type RootSnapshot = Arc<RootState>;

#[derive(Default)]
struct RootState {
    /// Held for a whole scan, so `latest` stays readable meanwhile.
    scan: Mutex<()>,
    latest: Mutex<Option<CachedSnapshot>>,
}

fn root_snapshot(key: SnapshotKey) -> Result<RootSnapshot, ArchitectureRequestError> {
    static SNAPSHOTS: OnceLock<Mutex<BTreeMap<SnapshotKey, RootSnapshot>>> = OnceLock::new();
    let mut roots = SNAPSHOTS
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    if roots.len() >= 4 && !roots.contains_key(&key) {
        let unused = roots
            .iter()
            .filter(|(_, value)| Arc::strong_count(value) == 1)
            .filter_map(|(key, value)| {
                value.latest.try_lock().ok().map(|cached| {
                    (
                        key.clone(),
                        cached.as_ref().map(|snapshot| snapshot.captured),
                    )
                })
            })
            .min_by_key(|(_, captured)| *captured)
            .map(|(key, _)| key);
        if let Some(unused) = unused {
            roots.remove(&unused);
        }
    }
    Ok(Arc::clone(
        roots
            .entry(key)
            .or_insert_with(|| Arc::new(RootState::default())),
    ))
}

fn latest_snapshot(
    root: &Path,
    options: &AnalysisOptions,
) -> Result<Option<Arc<ArchitectureSnapshot>>, ArchitectureRequestError> {
    let state = root_snapshot((root.to_path_buf(), options.cache_dir.clone()))?;
    let latest = state
        .latest
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    Ok(latest.as_ref().map(|cached| Arc::clone(&cached.snapshot)))
}

fn cached_snapshot(
    root: &Path,
    options: &AnalysisOptions,
    force: bool,
) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
    cached_snapshot_cancellable(root, options, force, None)
}

fn cached_snapshot_cancellable(
    root: &Path,
    options: &AnalysisOptions,
    force: bool,
    cancellation: Option<&AtomicBool>,
) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
    let requested = Instant::now();
    let cancelled = || cancellation.is_some_and(|flag| flag.load(Ordering::Relaxed));
    if cancelled() {
        return Err(ArchitectureRequestError::new(
            "cancelled",
            "Architecture analysis was cancelled",
        ));
    }
    let state = root_snapshot((root.to_path_buf(), options.cache_dir.clone()))?;
    let _scan = state
        .scan
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    if cancelled() {
        return Err(ArchitectureRequestError::new(
            "cancelled",
            "Architecture analysis was cancelled",
        ));
    }
    if let Some(snapshot) = state
        .latest
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?
        .as_ref()
        && ((!force && snapshot.captured.elapsed() < Duration::from_secs(30))
            || snapshot.captured >= requested)
    {
        return Ok(Arc::clone(&snapshot.snapshot));
    }
    let snapshot = Arc::new(
        legion_architecture::analyze_with_cancellation(root, options, &cancelled)
            .map_err(|error| ArchitectureRequestError::new("analysis_failed", error.to_string()))?,
    );
    *state
        .latest
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))? =
        Some(CachedSnapshot {
            snapshot: Arc::clone(&snapshot),
            captured: Instant::now(),
        });
    Ok(snapshot)
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn workspace_analysis_locks_are_independent() -> Result<(), Box<dyn std::error::Error>> {
        let temporary = tempfile::tempdir()?;
        let first = root_snapshot((temporary.path().join("first"), None)).map_err(|e| e.message)?;
        let locked = first.scan.lock().map_err(|_| "first lock")?;
        let same = root_snapshot((temporary.path().join("first"), None)).map_err(|e| e.message)?;
        assert!(Arc::ptr_eq(&first, &same));
        let second =
            root_snapshot((temporary.path().join("second"), None)).map_err(|e| e.message)?;
        assert!(second.scan.try_lock().is_ok());
        // A running scan must not block readers of the last one.
        assert!(first.latest.try_lock().is_ok());
        drop(locked);
        Ok(())
    }
}
