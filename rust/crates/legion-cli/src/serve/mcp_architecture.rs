use std::sync::Arc;

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::permissions::{EnvironmentScope, SessionGrantInput, grants_all_scopes};
use legion_server_runtime::architecture_service::{
    ArchitectureImpactInput, ArchitectureService, ArchitectureSnapshotInput,
    ArchitectureSourceInput,
};
use serde_json::{Value, json};

use super::AppState;
use super::mcp_milestones::McpCallerContext;

pub(super) fn tool(name: &impl Fn(&str) -> String) -> Value {
    let mut tool: Value = serde_json::from_str(include_str!("architecture_tool.json"))
        .expect("architecture tool schema");
    tool["name"] = json!(name("architecture_read"));
    tool
}

pub(super) async fn read(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    authorize(state, caller)?;
    let (project_id, bound_card) =
        super::mcp_workbench::resolve_target_project_and_card(state, caller, args)?;
    let requested_card = args.get("cardId").and_then(Value::as_str);
    if let (Some(bound), Some(requested)) = (bound_card.as_deref(), requested_card)
        && bound != requested
    {
        return Err("The feature must match this thread's bound feature.".into());
    }
    let project_id = ProjectId::new(project_id).map_err(|error| error.to_string())?;
    let card_id = requested_card
        .map(str::to_owned)
        .or(bound_card)
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    let service = ArchitectureService::new(
        Arc::clone(state.orchestrator.sink().db()),
        state.paths.state_dir.join("architecture"),
    );
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .ok_or("Missing architecture action.")?
        .to_owned();
    let scope = args.get("scope").and_then(Value::as_str).map(str::to_owned);
    let node_id = args
        .get("nodeId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let baseline_revision = args
        .get("baselineRevision")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let changed_paths = args
        .get("changedPaths")
        .map(|value| serde_json::from_value::<Vec<String>>(value.clone()))
        .transpose()
        .map_err(|error| error.to_string())?;
    tokio::task::spawn_blocking(move || match action.as_str() {
        "snapshot" => serde_json::to_value(
            service
                .snapshot(&ArchitectureSnapshotInput {
                    project_id,
                    card_id,
                    worktree_path: None,
                    scope,
                    nodes_only: false,
                    offset: 0,
                    only_if_changed: false,
                })
                .map_err(|error| error.message)?,
        )
        .map_err(|error| error.to_string()),
        "source" => serde_json::to_value(
            service
                .source(&ArchitectureSourceInput {
                    project_id,
                    card_id,
                    node_id: node_id.ok_or("Missing nodeId.")?,
                })
                .map_err(|error| error.message)?,
        )
        .map_err(|error| error.to_string()),
        "impact" => serde_json::to_value(
            service
                .impact(&ArchitectureImpactInput {
                    project_id,
                    card_id,
                    changed_paths: changed_paths.ok_or("Missing changedPaths.")?,
                    baseline_revision,
                })
                .map_err(|error| error.message)?,
        )
        .map_err(|error| error.to_string()),
        _ => Err("Unknown architecture action.".to_owned()),
    })
    .await
    .map_err(|error| error.to_string())?
}

fn authorize(state: &AppState, caller: &McpCallerContext) -> Result<(), String> {
    let Some(session_id) = &caller.session_id else {
        return if !state.runtime_http.require_auth || caller.subject.is_none() {
            Ok(())
        } else {
            Err("Architecture inspection requires filesystem read access.".into())
        };
    };
    let db = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|error| error.to_string())?;
    let scopes: String = db
        .query_row(
            "SELECT scopes FROM auth_sessions WHERE session_id = ?1 AND revoked_at IS NULL",
            [session_id],
            |row| row.get(0),
        )
        .map_err(|_| "Architecture inspection requires an active session.".to_owned())?;
    let session = SessionGrantInput {
        authenticated: true,
        scopes: Some(serde_json::from_str(&scopes).map_err(|error| error.to_string())?),
        permissions: None,
        server_update_scope: None,
    };
    if grants_all_scopes(&session, &[EnvironmentScope::FilesystemRead]) {
        Ok(())
    } else {
        Err("Architecture inspection requires filesystem read access.".into())
    }
}
