#![forbid(unsafe_code)]
//! Blast-radius `HumanGateCategory` classification, workspace autonomy mode setter,
//! and `.legion/workbench/sensors.json` persistence.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::ids::ProjectId;
use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::{
    HumanGateCategory, SensorKind, SensorStatus, SensorSummary, WorkbenchRequestError,
    WorkbenchRequestErrorCode, WorkbenchSetAutonomyModeInput, WorkbenchSetAutonomyModeResult,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{ensure_workbench_schema, set_project_autonomy_mode};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::context_pack::{internal_wb, invalid_in, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_diff::compute_turn_changed_files;
use crate::workflow_board_fs::is_symlink_or_reparse_point;

/// Payload accepted when an agent or check runner reports a sensor update via MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportSensorInput {
    /// Target project identifier.
    pub project_id: String,
    /// Stable sensor identifier.
    pub sensor_id: String,
    /// Human-readable sensor label.
    pub label: String,
    /// Sensor category (`computational` or `inferential`).
    pub kind: SensorKind,
    /// Observed sensor status (`passed`, `failed`, `running`, `skipped`, `unavailable`, `idle`).
    pub status: SensorStatus,
    /// Optional actionable summary or diagnostic detail.
    pub detail: Option<String>,
}

/// Sets the workspace `AutonomyMode` (`workbench.setAutonomyMode`), strictly requiring a human client caller.
pub fn set_autonomy_mode(
    conn: &Connection,
    caller_kind: RpcCallerKind,
    input: &WorkbenchSetAutonomyModeInput,
) -> Result<WorkbenchSetAutonomyModeResult, WorkbenchRequestError> {
    if caller_kind != RpcCallerKind::Client {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::HumanGateRequired,
            "Changing workspace autonomy mode requires an authenticated human client session; agent tokens are refused.",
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
    let now_iso = utc_now_iso();
    let state = set_project_autonomy_mode(conn, &proj.id, input.autonomy_mode, &now_iso)
        .map_err(map_wb_repo_err)?;
    Ok(WorkbenchSetAutonomyModeResult {
        project_id: ProjectId::new(&state.project_id).map_err(invalid_in)?,
        autonomy_mode: state.autonomy_mode,
        updated_at: state.updated_at,
    })
}

/// Records a reported sensor update into `<ws_root>/.legion/workbench/sensors.json`.
pub fn record_reported_sensor(
    conn: &Connection,
    input: &ReportSensorInput,
) -> Result<SensorSummary, WorkbenchRequestError> {
    let proj = find_project_by_id_or_workspace(conn, input.project_id.trim())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", input.project_id.trim()),
            )
        })?;
    let sensor_id = input.sensor_id.trim();
    let label = input.label.trim();
    if sensor_id.is_empty() || label.is_empty() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::InvalidInput,
            "sensorId and label cannot be empty",
        ));
    }
    let ws_root = PathBuf::from(&proj.workspace_root);
    let now_iso = utc_now_iso();
    let mut existing = read_reported_sensors(&ws_root);
    let updated = if let Some(prev) = existing.iter_mut().find(|s| s.sensor_id == sensor_id) {
        label.clone_into(&mut prev.label);
        prev.kind = input.kind;
        prev.status = input.status;
        if input.status == SensorStatus::Passed {
            prev.pass_count += 1;
        } else if input.status == SensorStatus::Failed {
            prev.fail_count += 1;
        }
        prev.last_run_at = Some(now_iso);
        prev.detail.clone_from(&input.detail);
        prev.clone()
    } else {
        let fresh = SensorSummary {
            sensor_id: sensor_id.to_owned(),
            label: label.to_owned(),
            kind: input.kind,
            status: input.status,
            pass_count: u64::from(input.status == SensorStatus::Passed),
            fail_count: u64::from(input.status == SensorStatus::Failed),
            last_run_at: Some(now_iso),
            detail: input.detail.clone(),
        };
        existing.push(fresh.clone());
        fresh
    };
    write_reported_sensors(&ws_root, &existing)?;
    Ok(updated)
}

/// Computes active blast-radius [`HumanGateCategory`] blockers from changed worktree files,
/// contract allowed paths, pending Ship stage, and pending unapplied Codify lessons.
#[must_use]
pub fn compute_active_human_gates(
    ws_root: &Path,
    contract_paths: &[String],
    awaiting_ship: bool,
    has_pending_codify: bool,
) -> Vec<HumanGateCategory> {
    let mut gates = BTreeSet::new();
    let mut all_paths = compute_turn_changed_files(ws_root, None);
    all_paths.extend(contract_paths.iter().cloned());

    for raw in &all_paths {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("auth")
            || lower.contains("oauth")
            || lower.contains("login")
            || lower.contains("session")
            || lower.contains("pairing")
        {
            gates.insert(gate_index(HumanGateCategory::Auth));
        }
        if lower.contains("payment")
            || lower.contains("billing")
            || lower.contains("stripe")
            || lower.contains("invoice")
        {
            gates.insert(gate_index(HumanGateCategory::Payments));
        }
        if lower.contains("permission")
            || lower.contains("rbac")
            || lower.contains("policy")
            || lower.starts_with(".harness")
        {
            gates.insert(gate_index(HumanGateCategory::Permissions));
        }
        if lower.contains("migration") && has_destructive_migration_marker(ws_root, raw) {
            gates.insert(gate_index(HumanGateCategory::DestructiveMigrations));
        }
    }
    if awaiting_ship {
        gates.insert(gate_index(HumanGateCategory::DeliveryShip));
    }
    if has_pending_codify {
        gates.insert(gate_index(HumanGateCategory::CodifyPromote));
    }
    gates.into_iter().filter_map(gate_from_index).collect()
}

const fn gate_index(gate: HumanGateCategory) -> u8 {
    match gate {
        HumanGateCategory::Auth => 0,
        HumanGateCategory::Payments => 1,
        HumanGateCategory::Permissions => 2,
        HumanGateCategory::DestructiveMigrations => 3,
        HumanGateCategory::DeliveryShip => 4,
        HumanGateCategory::CodifyPromote => 5,
    }
}

const fn gate_from_index(idx: u8) -> Option<HumanGateCategory> {
    match idx {
        0 => Some(HumanGateCategory::Auth),
        1 => Some(HumanGateCategory::Payments),
        2 => Some(HumanGateCategory::Permissions),
        3 => Some(HumanGateCategory::DestructiveMigrations),
        4 => Some(HumanGateCategory::DeliveryShip),
        5 => Some(HumanGateCategory::CodifyPromote),
        _ => None,
    }
}

fn has_destructive_migration_marker(ws_root: &Path, rel: &str) -> bool {
    let full = ws_root.join(rel);
    let Ok(meta) = fs::symlink_metadata(&full) else {
        return true;
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_file() {
        return false;
    }
    let Ok(text) = fs::read_to_string(&full) else {
        return false;
    };
    let upper = text.to_ascii_uppercase();
    upper.contains("DROP TABLE")
        || upper.contains("DROP COLUMN")
        || upper.contains("TRUNCATE")
        || upper.contains("DELETE FROM")
}

pub(crate) fn read_reported_sensors(ws_root: &Path) -> Vec<SensorSummary> {
    let path = ws_root
        .join(".legion")
        .join("workbench")
        .join("sensors.json");
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return Vec::new();
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_file() {
        return Vec::new();
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SensorSummary>>(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn write_reported_sensors(
    ws_root: &Path,
    sensors: &[SensorSummary],
) -> Result<(), WorkbenchRequestError> {
    let root_meta = fs::symlink_metadata(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    if is_symlink_or_reparse_point(&root_meta) {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Workspace root must not be a symlink",
        ));
    }
    let canonical = fs::canonicalize(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    let wb_dir = canonical.join(".legion").join("workbench");
    fs::create_dir_all(&wb_dir).map_err(|e| internal_wb(e.to_string()))?;
    let canonical_wb = fs::canonicalize(&wb_dir).map_err(|e| internal_wb(e.to_string()))?;
    if canonical_wb.strip_prefix(&canonical).is_err() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "`.legion/workbench` escapes workspace root",
        ));
    }
    let target = canonical_wb.join("sensors.json");
    let tmp = canonical_wb.join(format!(".sensors.json.{}.tmp", Uuid::new_v4().simple()));
    let bytes = serde_json::to_vec_pretty(sensors).map_err(|e| internal_wb(e.to_string()))?;
    fs::write(&tmp, bytes).map_err(|e| internal_wb(e.to_string()))?;
    fs::rename(&tmp, &target).map_err(|e| internal_wb(e.to_string()))
}
