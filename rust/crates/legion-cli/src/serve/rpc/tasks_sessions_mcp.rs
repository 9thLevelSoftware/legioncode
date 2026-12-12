//! Scheduled tasks CRUD/run handlers and agent session scan/import routing.

use std::sync::Arc;
#[path = "tasks_upsert.rs"]
mod upsert;
use upsert::upsert_task;

use legion_protocol::rpc_codec::RpcExit;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use uuid::Uuid;

use super::{AppState, agent_sessions, parse_payload, rpc_fail, rpc_fail_obj, tasks_webhooks_mcp};

pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    let result = match tag {
        "scheduledTasks.upsert" => upsert_task(state, payload),
        "scheduledTasks.setEnabled" => set_enabled(state, payload),
        "scheduledTasks.delete" => delete_task(state, payload),
        "scheduledTasks.runNow" => run_now(state, payload).await,
        "scheduledTasks.rotateWebhookToken"
        | "scheduledTasks.listWebhookDeliveries"
        | "scheduledTasks.getWebhookDelivery" => tasks_webhooks_mcp::dispatch(state, tag, payload),
        "agentSessions.scan" => agent_sessions::scan(state, payload),
        "agentSessions.import" => agent_sessions::import(state, payload).await,
        _ if tag.starts_with("mcpApps.") => tasks_webhooks_mcp::dispatch(state, tag, payload),
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    };
    if tag == "scheduledTasks.rotateWebhookToken" && matches!(result, RpcExit::Success { .. }) {
        task_service(state).notify_changed();
    }
    result
}

pub(crate) fn ensure_tasks_schema(conn: &Connection) -> Result<(), RpcExit> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS scheduled_tasks (
           task_id TEXT PRIMARY KEY,
           title TEXT NOT NULL,
           prompt TEXT NOT NULL,
           enabled INTEGER NOT NULL,
           schedule_json TEXT NOT NULL,
           project_id TEXT NOT NULL,
           thread_id TEXT,
           workspace_strategy_json TEXT NOT NULL,
           model_selection_json TEXT NOT NULL,
           runtime_mode TEXT NOT NULL,
           interaction_mode TEXT NOT NULL,
           created_by TEXT NOT NULL,
           creation_source TEXT NOT NULL,
           created_at TEXT NOT NULL,
           updated_at TEXT NOT NULL,
           next_run_at TEXT,
           last_run_at TEXT,
           last_run_status TEXT NOT NULL,
           last_run_error TEXT,
           run_count INTEGER NOT NULL,
           webhook_token TEXT,
           webhook_secret TEXT,
           thread_mode TEXT NOT NULL DEFAULT 'new_thread'
         );
         CREATE TABLE IF NOT EXISTS scheduled_task_webhook_deliveries (
           delivery_id TEXT PRIMARY KEY,
           task_id TEXT NOT NULL,
           received_at TEXT NOT NULL,
           method TEXT NOT NULL,
           query TEXT NOT NULL,
           headers_json TEXT NOT NULL,
           body TEXT NOT NULL,
           body_bytes INTEGER NOT NULL,
           body_truncated INTEGER NOT NULL,
           outcome TEXT NOT NULL,
           signature_verified INTEGER NOT NULL,
           missing_fields_json TEXT NOT NULL,
           rendered_prompt TEXT,
           error TEXT
         );",
    )
    .map_err(|e| task_err(&e.to_string()))
}

pub(crate) fn task_err(detail: &str) -> RpcExit {
    rpc_fail_obj(json!({
        "_tag": "ScheduledTaskError",
        "message": detail,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetEnabledPayload {
    #[serde(alias = "id")]
    task_id: String,
    enabled: bool,
}

fn set_enabled(state: &AppState, payload: Value) -> RpcExit {
    let req: SetEnabledPayload = match parse_payload(payload) {
        Ok(req) => req,
        Err(error) => return error,
    };
    match task_service(state).set_enabled(&req.task_id, req.enabled) {
        Ok(task) => RpcExit::Success {
            value: json!({"task":task}),
        },
        Err(error) => task_err(&error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskIdPayload {
    #[serde(alias = "id")]
    pub(crate) task_id: String,
}

fn delete_task(state: &AppState, payload: Value) -> RpcExit {
    let req: TaskIdPayload = match parse_payload(payload) {
        Ok(req) => req,
        Err(error) => return error,
    };
    match task_service(state).delete(&req.task_id) {
        Ok(()) => RpcExit::Success {
            value: json!({"id":req.task_id}),
        },
        Err(error) => task_err(&error),
    }
}

async fn run_now(state: &Arc<AppState>, payload: Value) -> RpcExit {
    let req: TaskIdPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let service = task_service(state);
    match service
        .run(&req.task_id, &format!("manual:{}", Uuid::new_v4()), None)
        .await
    {
        Ok(task) => RpcExit::Success {
            value: json!({ "task": task }),
        },
        Err(error) => task_err(&error),
    }
}

pub(crate) fn task_service(
    state: &AppState,
) -> Arc<legion_server_runtime::scheduled_tasks::ScheduledTaskService> {
    Arc::clone(state.runtime_http.scheduled_tasks.get_or_init(|| {
        Arc::new(
            legion_server_runtime::scheduled_tasks::ScheduledTaskService::new(
                Arc::clone(&state.orchestrator),
                state.paths.worktrees_dir.clone(),
                Some(state.paths.settings_path.clone()),
            ),
        )
    }))
}
