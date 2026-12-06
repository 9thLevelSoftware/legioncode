#![forbid(unsafe_code)]
//! Layer 3 Harness Engineering: Read-only `.harness/` workspace inspection
//! (`policy.json`, `metrics.jsonl`, `memory/bugs/BUG-*.yaml`, `hook_tests/`) and
//! sanctioned human-only `.harness/policy.json` override writer (`workbench.updateHarnessPolicy`).

use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::ids::ProjectId;
use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::{
    AegisCanaryStatus, HarnessRuleOverride, WorkbenchRequestError, WorkbenchRequestErrorCode,
    WorkbenchUpdateHarnessPolicyInput, WorkbenchUpdateHarnessPolicyResult,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{ensure_workbench_schema, set_project_policy_overrides};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::aegis_bridge_cli::probe_aegis_canary;
use crate::aegis_bridge_parse::{
    count_hook_test_fixtures, is_regular_non_symlink, read_bug_memories, read_metrics_jsonl,
    read_policy_overrides_file,
};
use crate::context_pack::{internal_wb, invalid_in, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_fs::is_symlink_or_reparse_point;

/// Aggregated per-rule incident statistics extracted from `.harness/metrics.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AegisRuleMetric {
    /// Matched `PreToolUse` rule identifier.
    pub rule_id: String,
    /// Observed verdict (`deny` or `ask`).
    pub verdict: String,
    /// Total occurrences recorded in `.harness/metrics.jsonl`.
    pub count: u64,
    /// Representative blocked command or path excerpt.
    pub sample_target: Option<String>,
    /// Representative rule message or reason.
    pub sample_reason: Option<String>,
    /// Collected incident IDs or line references.
    pub incident_refs: Vec<String>,
}

/// Parsed bug memory entry from `.harness/memory/bugs/BUG-*.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AegisBugMemory {
    /// Bug identifier (`e.g. "BUG-001"`).
    pub bug_id: String,
    /// Relative path under `.harness/memory/bugs/`.
    pub relative_path: String,
    /// Concise bug title.
    pub title: String,
    /// Summary or root cause description.
    pub summary: String,
    /// Optional associated lint/policy rule ID.
    pub rule_id: Option<String>,
    /// Optional `"Do instead:"` guidance.
    pub do_instead: Option<String>,
    /// Observed recurrence count (`>= 1`).
    pub occurrences: u64,
}

/// Snapshot of `.harness/` workspace files read without mutating disk.
#[derive(Debug, Clone)]
pub struct WorkspaceHarnessInspection {
    /// Whether `.harness/` exists as a confined non-symlink directory.
    pub harness_present: bool,
    /// Relative path `.harness/policy.json` if present.
    pub policy_path: Option<String>,
    /// Rule overrides parsed from `.harness/policy.json`.
    pub file_overrides: Vec<HarnessRuleOverride>,
    /// Total `deny` incidents in `.harness/metrics.jsonl`.
    pub denied_incidents: u64,
    /// Total `ask` escalations in `.harness/metrics.jsonl`.
    pub asked_incidents: u64,
    /// Per-rule incident aggregations.
    pub rule_metrics: Vec<AegisRuleMetric>,
    /// Parsed `BUG-*.yaml` entries.
    pub bug_memories: Vec<AegisBugMemory>,
    /// `(total_fixtures, valid_json_fixtures)` under `.harness/hook_tests/`.
    pub hook_test_counts: (u64, u64),
}

/// Inspects `.harness/` in `ws_root` safely (read-only, refusing symlinks/reparse points).
#[must_use]
pub fn inspect_workspace_harness(ws_root: &Path) -> WorkspaceHarnessInspection {
    let Some(harness_dir) = resolve_confined_harness_dir_if_exists(ws_root) else {
        return WorkspaceHarnessInspection {
            harness_present: false,
            policy_path: None,
            file_overrides: Vec::new(),
            denied_incidents: 0,
            asked_incidents: 0,
            rule_metrics: Vec::new(),
            bug_memories: Vec::new(),
            hook_test_counts: (0, 0),
        };
    };

    let policy_file = harness_dir.join("policy.json");
    let (policy_path, file_overrides) = if is_regular_non_symlink(&policy_file) {
        (
            Some(".harness/policy.json".to_owned()),
            read_policy_overrides_file(&policy_file),
        )
    } else {
        (None, Vec::new())
    };

    let (denied_incidents, asked_incidents, rule_metrics) =
        read_metrics_jsonl(&harness_dir.join("metrics.jsonl"));
    let bug_memories = read_bug_memories(&harness_dir.join("memory").join("bugs"));
    let hook_test_counts = count_hook_test_fixtures(&harness_dir.join("hook_tests"));

    WorkspaceHarnessInspection {
        harness_present: true,
        policy_path,
        file_overrides,
        denied_incidents,
        asked_incidents,
        rule_metrics,
        bug_memories,
        hook_test_counts,
    }
}

/// Probes `ah doctor --json` and `ah stats --json` when `ah` is on `PATH`, combining with
/// `.harness/` inspection without ever faking availability or pass status.
pub async fn evaluate_aegis_status(
    ws_root: &Path,
) -> (WorkspaceHarnessInspection, AegisCanaryStatus) {
    let inspection = inspect_workspace_harness(ws_root);
    let canary = probe_aegis_canary(ws_root, &inspection).await;
    (inspection, canary)
}

/// Updates `.harness/policy.json` and `workbench_project_modes.policy_overrides_json`.
///
/// Strictly requires `RpcCallerKind::Client` (interactive human session) and refuses symlinks
/// or reparse points anywhere along `<workspace>/.harness/policy.json`.
pub fn update_harness_policy(
    conn: &Connection,
    caller_kind: RpcCallerKind,
    input: &WorkbenchUpdateHarnessPolicyInput,
) -> Result<WorkbenchUpdateHarnessPolicyResult, WorkbenchRequestError> {
    if caller_kind != RpcCallerKind::Client {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::HumanGateRequired,
            "Updating .harness/policy.json requires an authenticated human client session; agent tokens are strictly refused.",
        ));
    }
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let proj = find_project_by_id_or_workspace(conn, input.project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", input.project_id.as_str()),
            )
        })?;

    let ws_root = PathBuf::from(&proj.workspace_root);
    let now_iso = utc_now_iso();
    write_confined_harness_policy(&ws_root, &input.overrides, &now_iso)?;
    let state = set_project_policy_overrides(conn, &proj.id, &input.overrides, &now_iso)
        .map_err(map_wb_repo_err)?;

    Ok(WorkbenchUpdateHarnessPolicyResult {
        project_id: ProjectId::new(&state.project_id).map_err(invalid_in)?,
        overrides: state.policy_overrides,
        updated_at: state.updated_at,
    })
}

pub(crate) fn write_confined_harness_policy(
    ws_root: &Path,
    overrides: &[HarnessRuleOverride],
    now_iso: &str,
) -> Result<(), WorkbenchRequestError> {
    if !ws_root.is_dir() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::ProjectNotFound,
            format!("Workspace root `{}` does not exist", ws_root.display()),
        ));
    }
    let root_meta = fs::symlink_metadata(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    if is_symlink_or_reparse_point(&root_meta) {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Refusing to write .harness/policy.json: workspace root is a symlink or reparse point",
        ));
    }
    let canonical_root = fs::canonicalize(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    let harness_dir = canonical_root.join(".harness");
    if let Ok(meta) = fs::symlink_metadata(&harness_dir) {
        if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
            return Err(WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::PolicyDenied,
                "Refusing to write .harness/policy.json: `.harness` is a symlink, reparse point, or non-directory",
            ));
        }
    } else {
        fs::create_dir_all(&harness_dir).map_err(|e| internal_wb(e.to_string()))?;
    }
    let canonical_harness =
        fs::canonicalize(&harness_dir).map_err(|e| internal_wb(e.to_string()))?;
    if canonical_harness.strip_prefix(&canonical_root).is_err() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "`.harness` resolves outside workspace root",
        ));
    }

    let policy_path = canonical_harness.join("policy.json");
    if let Ok(meta) = fs::symlink_metadata(&policy_path)
        && is_symlink_or_reparse_point(&meta)
    {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Refusing to overwrite symlinked `.harness/policy.json`",
        ));
    }

    let mut doc_obj = fs::read_to_string(&policy_path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_else(Map::new);
    doc_obj
        .entry("version".to_owned())
        .or_insert_with(|| json!(1));
    doc_obj.insert(
        "overrides".to_owned(),
        serde_json::to_value(overrides).map_err(|e| internal_wb(e.to_string()))?,
    );
    doc_obj.insert("updatedAt".to_owned(), Value::String(now_iso.to_owned()));

    let serialized = serde_json::to_vec_pretty(&Value::Object(doc_obj))
        .map_err(|e| internal_wb(e.to_string()))?;
    let tmp_path = canonical_harness.join(format!(".policy.json.{}.tmp", Uuid::new_v4().simple()));
    fs::write(&tmp_path, serialized).map_err(|e| internal_wb(e.to_string()))?;
    fs::rename(&tmp_path, &policy_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        internal_wb(format!("Failed finalizing .harness/policy.json: {e}"))
    })
}

fn resolve_confined_harness_dir_if_exists(ws_root: &Path) -> Option<PathBuf> {
    let root_meta = fs::symlink_metadata(ws_root).ok()?;
    if is_symlink_or_reparse_point(&root_meta) || !root_meta.is_dir() {
        return None;
    }
    let canonical_root = fs::canonicalize(ws_root).ok()?;
    let harness = canonical_root.join(".harness");
    let meta = fs::symlink_metadata(&harness).ok()?;
    if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
        return None;
    }
    let canonical_harness = fs::canonicalize(&harness).ok()?;
    canonical_harness
        .strip_prefix(&canonical_root)
        .is_ok()
        .then_some(canonical_harness)
}
