//! Scoped Harness & Loop Workbench MCP tools (`legion_workbench_read_context_pack`,
//! `legion_workbench_propose_lesson`, `legion_workbench_report_sensor`) and
//! `AutonomyMode`-aware tool exposure filtering.

#[path = "mcp_workbench_tools.rs"]
mod tools;
pub(super) use tools::list_workbench_tools;

use std::sync::Arc;

use legion_contracts::ids::{ProjectId, WorkbenchLessonId, WorkflowCardId};
use legion_contracts::workbench::{
    AutonomyMode, LessonTargetKind, SensorKind, SensorStatus, WorkbenchGetContextPackInput,
    WorkbenchProposeLessonInput, WorkbenchRefreshContextPackInput,
};
use legion_persistence::workbench_repo::get_project_mode_state;
use legion_persistence::workflow_board_repo::{get_card_detail, get_latest_stage_run_for_thread};
use legion_server_runtime::WorkbenchService;
use legion_server_runtime::workbench_sensors::ReportSensorInput;
use legion_workflows::feedback_types::FeedbackMode;
use serde_json::{Map, Value};

use super::AppState;
use super::mcp_milestones::McpCallerContext;
use super::rpc::workflows_feedback::read_feedback_mode;

/// Top-level keys strictly forbidden on agent-facing workbench MCP calls to prevent human-gate bypasses.
pub const FORBIDDEN_TOP_LEVEL_KEYS: &[&str] = &[
    "approve",
    "approved",
    "apply",
    "applied",
    "dismiss",
    "dismissed",
    "status",
    "action",
    "resolvelesson",
    "resolve_lesson",
    "resolvedby",
    "resolved_by",
    "resolvedat",
    "resolved_at",
    "resolutionnote",
    "resolution_note",
    "updateharnesspolicy",
    "update_harness_policy",
    "setautonomymode",
    "set_autonomy_mode",
    "autonomymode",
    "autonomy_mode",
    "overrides",
];

/// Resolves an explicitly configured [`AutonomyMode`] and optional bound card stage for `caller`.
pub(super) fn resolve_caller_autonomy_scope(
    state: &AppState,
    caller: &McpCallerContext,
    args_project_id: Option<&str>,
) -> (Option<AutonomyMode>, bool) {
    if caller.shows_outside_only() {
        return (None, false);
    }
    let Ok(conn) = state.orchestrator.sink().db().lock() else {
        return (None, false);
    };
    // A leased turn belongs to one project, so its arguments cannot choose another's mode.
    let leased_project = match (&caller.chat_authority, &caller.draft_authority) {
        (Some(chat), _) => Some(chat.project_id()),
        (None, Some(draft)) => Some(draft.project_id()),
        (None, None) => None,
    };
    let mut resolved_project = leased_project
        .or(args_project_id)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut has_bound_stage = false;

    if let Some(tid) = caller.thread_id.as_deref() {
        if let Ok(Some(sr)) = get_latest_stage_run_for_thread(&conn, tid) {
            has_bound_stage = true;
            if resolved_project.is_none()
                && let Ok(detail) = get_card_detail(&conn, &sr.card_id)
            {
                resolved_project = Some(detail.card.project_id);
            }
        }
        if resolved_project.is_none()
            && let Ok(proj_json) = conn.query_row(
                "SELECT payload_json FROM orchestration_v2_projection_threads WHERE thread_id = ?1 LIMIT 1",
                rusqlite::params![tid],
                |r| r.get::<_, String>(0),
            )
            && let Ok(val) = serde_json::from_str::<Value>(&proj_json)
            && let Some(pid) = val.get("projectId").and_then(Value::as_str)
        {
            resolved_project = Some(pid.to_owned());
        }
    }

    let explicit_mode = resolved_project
        .as_deref()
        .and_then(|pid| get_project_mode_state(&conn, pid).ok().flatten())
        .map(|s| s.autonomy_mode);
    (explicit_mode, has_bound_stage)
}

/// Enforces `AutonomyMode` access for a `canonical` MCP tool suffix on `tools/call`.
pub(super) fn enforce_autonomy_tool_access(
    state: &AppState,
    caller: &McpCallerContext,
    canonical: &str,
    args: &Value,
) -> Result<(), String> {
    let args_pid = args.get("projectId").and_then(Value::as_str);
    let (Some(mode), _) = resolve_caller_autonomy_scope(state, caller, args_pid) else {
        return Ok(());
    };
    match mode {
        AutonomyMode::Manual => Err(
            "Autonomy mode `manual` disables autonomous MCP tool execution for this project. Do instead: wait for human operator action."
                .to_owned(),
        ),
        AutonomyMode::Assist => {
            let is_read_only = matches!(
                canonical,
                "project_list"
                    | "thread_list"
                    | "thread_read"
                    | "workflow_board_read_brief"
                    | "workbench_read_context_pack"
                    | "architecture_read"
            );
            if is_read_only {
                Ok(())
            } else {
                Err(format!(
                    "Autonomy mode `assist` restricts agent threads to read-only inspection tools; `{canonical}` is not permitted."
                ))
            }
        }
        AutonomyMode::Delegate | AutonomyMode::Automate => Ok(()),
    }
}

/// Handles `legion_workbench_read_context_pack`.
pub(super) fn handle_read_context_pack(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    let (project_id_str, bound_card) = resolve_target_project_and_card(state, caller, args)?;
    let requested_card = args
        .get("cardId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let (Some(bound), Some(req)) = (bound_card.as_deref(), requested_card)
        && bound != req
    {
        return Err(format!(
            "Cross-card access refused: stage thread is bound to card `{bound}`, not `{req}`."
        ));
    }
    let effective_card = requested_card
        .map(str::to_owned)
        .or(bound_card)
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    let run_id = args
        .get("runId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let project_id = ProjectId::new(&project_id_str).map_err(|e| e.to_string())?;
    let svc = build_svc(state);
    let fb_on = read_feedback_mode(state) != FeedbackMode::Off;

    let report = if args.get("refresh").and_then(Value::as_bool) == Some(true) {
        let budget = args.get("repoMapBudgetLines").and_then(Value::as_u64);
        svc.refresh_context_pack(
            &WorkbenchRefreshContextPackInput {
                project_id,
                card_id: effective_card,
                run_id,
                repo_map_budget_lines: budget,
            },
            fb_on,
        )
        .map_err(|e| e.message)?
    } else {
        svc.get_context_pack(
            &WorkbenchGetContextPackInput {
                project_id,
                card_id: effective_card,
                run_id,
            },
            fb_on,
        )
        .map_err(|e| e.message)?
    };
    serde_json::to_value(report).map_err(|e| e.to_string())
}

/// Handles `legion_workbench_propose_lesson` (strictly proposal-only, zero promotion bypass).
pub(super) fn handle_propose_lesson(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "Arguments must be a JSON object.".to_owned())?;
    guard_forbidden_keys(obj, "legion_workbench_propose_lesson")?;
    let (project_id_str, _) = resolve_target_project_and_card(state, caller, args)?;

    let mut payload = obj.clone();
    payload.insert("projectId".to_owned(), Value::String(project_id_str));
    if let Some(lid) = payload.get("lessonId").and_then(Value::as_str) {
        let _ = WorkbenchLessonId::new(lid).map_err(|e| e.to_string())?;
    }
    let tk_val = payload
        .get("targetKind")
        .cloned()
        .ok_or_else(|| "Missing required `targetKind`.".to_owned())?;
    let _: LessonTargetKind =
        serde_json::from_value(tk_val).map_err(|e| format!("Invalid `targetKind`: {e}"))?;

    let input: WorkbenchProposeLessonInput = serde_json::from_value(Value::Object(payload))
        .map_err(|e| format!("Invalid proposeLesson payload: {e}"))?;
    let proposal = build_svc(state)
        .propose_lesson(&input)
        .map_err(|e| e.message)?;
    serde_json::to_value(proposal).map_err(|e| e.to_string())
}

/// Handles `legion_workbench_report_sensor`.
pub(super) fn handle_report_sensor(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "Arguments must be a JSON object.".to_owned())?;
    guard_forbidden_keys(obj, "legion_workbench_report_sensor")?;
    let (project_id, _) = resolve_target_project_and_card(state, caller, args)?;
    let kind_val = obj
        .get("kind")
        .cloned()
        .ok_or_else(|| "Missing `kind`.".to_owned())?;
    let status_val = obj
        .get("sensorStatus")
        .cloned()
        .ok_or_else(|| "Missing `sensorStatus`.".to_owned())?;
    let summary = build_svc(state)
        .report_sensor(&ReportSensorInput {
            project_id,
            sensor_id: req_str(obj, "sensorId")?,
            label: req_str(obj, "label")?,
            kind: serde_json::from_value::<SensorKind>(kind_val)
                .map_err(|e| format!("Invalid sensor `kind`: {e}"))?,
            status: serde_json::from_value::<SensorStatus>(status_val)
                .map_err(|e| format!("Invalid `sensorStatus`: {e}"))?,
            detail: obj.get("detail").and_then(Value::as_str).map(str::to_owned),
        })
        .map_err(|e| e.message)?;
    serde_json::to_value(summary).map_err(|e| e.to_string())
}

fn guard_forbidden_keys(obj: &Map<String, Value>, tool_label: &str) -> Result<(), String> {
    for key in obj.keys() {
        let lower = key.trim().to_ascii_lowercase();
        if FORBIDDEN_TOP_LEVEL_KEYS.contains(&lower.as_str()) {
            return Err(format!(
                "Forbidden human-gate or policy parameter `{key}` in {tool_label}. Agents cannot approve lessons, change status, or override harness policy."
            ));
        }
    }
    Ok(())
}

pub(super) fn resolve_target_project_and_card(
    state: &AppState,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<(String, Option<String>), String> {
    let explicit_pid = args
        .get("projectId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let conn = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "Database mutex poisoned.".to_owned())?;

    if let Some(tid) = caller.thread_id.as_deref()
        && let Ok(Some(sr)) = get_latest_stage_run_for_thread(&conn, tid)
        && let Ok(detail) = get_card_detail(&conn, &sr.card_id)
    {
        if let Some(ref req_pid) = explicit_pid
            && req_pid != &detail.card.project_id
        {
            return Err(format!(
                "Cross-project access refused: stage thread belongs to project `{}`, not `{req_pid}`.",
                detail.card.project_id
            ));
        }
        return Ok((detail.card.project_id, Some(sr.card_id)));
    }
    if let Some(pid) = explicit_pid {
        return Ok((pid, None));
    }
    if let Some(tid) = caller.thread_id.as_deref()
        && let Ok(proj_json) = conn.query_row(
            "SELECT payload_json FROM orchestration_v2_projection_threads WHERE thread_id = ?1 LIMIT 1",
            rusqlite::params![tid],
            |r| r.get::<_, String>(0),
        )
        && let Ok(val) = serde_json::from_str::<Value>(&proj_json)
        && let Some(pid) = val.get("projectId").and_then(Value::as_str)
    {
        return Ok((pid.to_owned(), None));
    }
    Err("Missing required `projectId` parameter.".to_owned())
}

fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("Missing required `{key}` parameter."))
}

fn build_svc(state: &AppState) -> WorkbenchService {
    WorkbenchService::new(
        Arc::clone(state.orchestrator.sink().db()),
        state.runtime_http.workflow_manager.clone(),
    )
}
