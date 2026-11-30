//! Authenticated `/api/projects` & `/api/projects/mutate` handlers backed by `legion_persistence::project_store`.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use legion_persistence::project_store::{
    CreateProjectInput, archive_project, create_project, ensure_project_store_schema,
    find_project_by_id_or_workspace, list_non_deleted_projects, rename_project,
    soft_delete_project, unarchive_project,
};
use rusqlite::{Connection, params};
use serde_json::json;

use crate::error::ServerRuntimeError;
use crate::http_api::RuntimeHttpState;
use crate::http_auth_guard::{authorize_request, authorize_scopes, parse_authorized_json};
use crate::http_projects_models::{
    HttpProject, HttpProjectSnapshot, ProjectMutateRequest, apply_extra_fields,
};
use crate::http_projects_read::{
    apply_saved_project_settings, apply_saved_project_settings_snapshot,
};
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_execute_admission::root_execute_owns_project;
use crate::workflow_board_locks::try_acquire_product_edit as try_acquire_project_dispatch;
use legion_contracts::permissions::{EnvironmentScope, required_scopes_for_project_mutation};

/// `GET /api/projects` — return all non-deleted projects after `BUG-03` credential check.
pub(crate) async fn handle_get_projects(
    State(state): State<Arc<RuntimeHttpState>>,
    headers: HeaderMap,
) -> Result<Response, ServerRuntimeError> {
    let _principal = authorize_request(
        &state,
        &headers,
        &[EnvironmentScope::OrchestrationRead],
        false,
    )?;
    let conn = state
        .db()
        .lock()
        .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
    ensure_project_store_schema(&conn)?;
    let snapshot = apply_saved_project_settings_snapshot(&state, build_snapshot(&conn)?);
    Ok((StatusCode::OK, Json(snapshot)).into_response())
}

/// `POST /api/projects/mutate` — execute `project.create`, `project.update`, or `project.delete`.
pub(crate) async fn handle_mutate_project(
    State(state): State<Arc<RuntimeHttpState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerRuntimeError> {
    let (principal, req): (_, ProjectMutateRequest) = parse_authorized_json(
        &state,
        &headers,
        &[EnvironmentScope::OrchestrationOperate],
        true,
        &body,
    )?;
    let now_iso = utc_now_iso();
    let op = req
        .op_type
        .as_deref()
        .or(req.action.as_deref())
        .map_or("", str::trim);
    let required_scopes = required_scopes_for_project_mutation(op, req.scripts.as_ref())
        .map_err(|err| ServerRuntimeError::BadRequest(err.to_string()))?;
    authorize_scopes(&principal, &required_scopes, true)?;
    let is_v2_command = req.command_id.is_some();

    let conn = state
        .db()
        .lock()
        .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
    ensure_project_store_schema(&conn)?;

    let project = match op {
        "project.create" | "create" => Some(apply_create(&conn, &req, &now_iso)?),
        "project.update" | "update" => Some(apply_update(
            &conn,
            state.orchestrator.as_ref(),
            &req,
            &now_iso,
        )?),
        "project.archive" | "archive" => {
            let target = resolve_target(&req)?;
            Some(HttpProject::from(archive_project(&*conn, &target)?))
        }
        "project.unarchive" | "unarchive" => {
            let target = resolve_target(&req)?;
            Some(HttpProject::from(unarchive_project(
                &*conn,
                &target,
                req.title.as_deref(),
            )?))
        }
        "project.delete" | "delete" => {
            let target = resolve_target(&req)?;
            let deleted = soft_delete_project(&*conn, &target, req.force.unwrap_or(false))?;
            is_v2_command.then(|| HttpProject::from(deleted.project))
        }
        other => {
            return Err(ServerRuntimeError::BadRequest(format!(
                "unsupported project mutation `{other}`"
            )));
        }
    };

    let project = project.map(|p| apply_saved_project_settings(&state, p));
    if is_v2_command && let Some(project_val) = project {
        return Ok((StatusCode::OK, Json(project_val)).into_response());
    }
    let snapshot = apply_saved_project_settings_snapshot(&state, build_snapshot(&conn)?);
    Ok((
        StatusCode::OK,
        Json(json!({
            "project": project,
            "snapshot": snapshot,
        })),
    )
        .into_response())
}

fn resolve_target(req: &ProjectMutateRequest) -> Result<String, ServerRuntimeError> {
    req.project_id
        .as_deref()
        .or(req.id.as_deref())
        .or(req.workspace_root.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| ServerRuntimeError::BadRequest("missing projectId or id".to_owned()))
}

fn apply_create(
    conn: &Connection,
    req: &ProjectMutateRequest,
    now_iso: &str,
) -> Result<HttpProject, ServerRuntimeError> {
    let ws = req
        .workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ServerRuntimeError::BadRequest("missing workspaceRoot".to_owned()))?;
    if req.create_workspace_root_if_missing == Some(true) && !std::path::Path::new(ws).exists() {
        std::fs::create_dir_all(ws).map_err(|err| {
            ServerRuntimeError::BadRequest(format!("failed to create workspaceRoot `{ws}`: {err}"))
        })?;
    }
    let mut input = CreateProjectInput::new(ws).with_now_iso(now_iso);
    if let Some(id) = req.project_id.as_deref().or(req.id.as_deref()) {
        input = input.with_project_id(id);
    }
    if let Some(ref title) = req.title {
        input = input.with_title(title);
    }
    if let Some(ref scripts) = req.scripts {
        input = input.with_scripts_json(serde_json::to_string(scripts)?);
    }
    let created = create_project(conn, &input)?;
    apply_extra_fields(conn, &created.id, req, now_iso)?;
    reload_project(conn, &created.id)
}

fn apply_update(
    conn: &Connection,
    orchestrator: Option<&Arc<legion_orchestrator::Orchestrator>>,
    req: &ProjectMutateRequest,
    now_iso: &str,
) -> Result<HttpProject, ServerRuntimeError> {
    let target = resolve_target(req)?;
    let existing = find_project_by_id_or_workspace(conn, &target)?
        .ok_or_else(|| ServerRuntimeError::NotFound(target.clone()))?;
    let project_id = existing.id;
    let workspace_root = req.workspace_root.as_deref().map(str::trim);
    if workspace_root == Some("") {
        return Err(ServerRuntimeError::BadRequest(
            "workspaceRoot cannot be empty".to_owned(),
        ));
    }
    let root_changes = workspace_root.is_some_and(|root| root != existing.workspace_root);
    let _dispatch_admission = if root_changes {
        let conflict = || {
            ServerRuntimeError::Conflict(
            "A Root Execute writer is starting, queued, or active. Settle or reconcile it before changing the project root.".to_owned(),
        )
        };
        let permit = orchestrator
            .map(|orchestrator| try_acquire_project_dispatch(orchestrator, &project_id))
            .transpose()
            .map_err(|()| conflict())?;
        if root_execute_owns_project(conn, &project_id)? {
            return Err(conflict());
        }
        permit
    } else {
        None
    };

    if let Some(ref new_title) = req.title {
        let _ = rename_project(conn, &project_id, new_title)?;
    }
    if let Some(archived) = req.archived {
        if archived {
            let _ = archive_project(conn, &project_id)?;
        } else {
            let _ = unarchive_project(conn, &project_id, req.title.as_deref())?;
        }
    }
    if let Some(root) = workspace_root.filter(|_| root_changes) {
        conn.execute(
            "UPDATE projection_projects SET workspace_root = ?1, updated_at = ?2 WHERE project_id = ?3",
            params![root, now_iso, project_id],
        )?;
    }
    if let Some(ref scripts) = req.scripts {
        let json_str = serde_json::to_string(scripts)?;
        conn.execute(
            "UPDATE projection_projects SET scripts_json = ?1, updated_at = ?2 WHERE project_id = ?3",
            params![json_str, now_iso, project_id],
        )?;
    }
    apply_extra_fields(conn, &project_id, req, now_iso)?;
    reload_project(conn, &project_id)
}

fn reload_project(conn: &Connection, project_id: &str) -> Result<HttpProject, ServerRuntimeError> {
    let rec = find_project_by_id_or_workspace(conn, project_id)?
        .ok_or_else(|| ServerRuntimeError::NotFound(project_id.to_owned()))?;
    Ok(HttpProject::from(rec))
}

fn build_snapshot(conn: &Connection) -> Result<HttpProjectSnapshot, ServerRuntimeError> {
    let records = list_non_deleted_projects(conn)?;
    Ok(HttpProjectSnapshot {
        projects: records.into_iter().map(HttpProject::from).collect(),
        updated_at: utc_now_iso(),
    })
}
