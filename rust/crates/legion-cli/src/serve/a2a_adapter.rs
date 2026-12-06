//! Isolated Agent-to-Agent (A2A) protocol adapter serving `GET /.well-known/agent.json`
//! (Agent Card advertising Control Contract + Autonomy Modes + Sandboxed Worker capabilities)
//! and authenticated `POST /a2a` JSON-RPC task lifecycle (`tasks/send`, `tasks/get`, `tasks/cancel`).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use legion_contracts::brand::ACTIVE_BRAND;
use legion_contracts::permissions::EnvironmentScope;
use legion_server_runtime::{ServerRuntimeError, authenticate_headers, authorize_scopes};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::AppState;
use super::a2a_backend::AppA2aBackend;
pub(crate) use super::a2a_backend::LiveA2aRegistry;

/// Future alias for decoupled [`A2aTaskBackend`] trait methods.
pub type A2aBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Normalized A2A Task lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum A2aTaskState {
    /// Accepted and queued.
    Submitted,
    /// Actively executing turns or DAG steps.
    Working,
    /// Paused on a human blast-radius gate or `ask` question.
    InputRequired,
    /// Settled cleanly.
    Completed,
    /// Terminated by caller or operator.
    Canceled,
    /// Terminated with an error.
    Failed,
}

/// Wire representation of an A2A Task returned by `/a2a`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A2aTask {
    /// Stable A2A task identifier.
    pub id: String,
    /// Optional mapped `LegionCode` thread or workflow run ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Current A2A status object.
    pub status: A2aTaskStatus,
    /// Task metadata (bound project, backend kind, autonomy mode, control contract).
    pub metadata: Value,
}

/// Status block inside [`A2aTask`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct A2aTaskStatus {
    /// Lifecycle state.
    pub state: A2aTaskState,
    /// Optional human-readable status or gate message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Value>,
    /// ISO-8601 status timestamp.
    pub timestamp: String,
}

/// Adapter trait decoupling the A2A HTTP/JSON-RPC surface from `Orchestrator` & `WorkflowEngine`.
pub trait A2aTaskBackend: Send + Sync {
    /// Submits a new task under Control Contract & Autonomy Mode governance.
    fn submit_task<'a>(&'a self, params: &'a Value) -> A2aBoxFuture<'a, Result<A2aTask, String>>;
    /// Queries current status of `task_id`.
    fn get_task<'a>(&'a self, task_id: &'a str) -> A2aBoxFuture<'a, Result<A2aTask, String>>;
    /// Cancels `task_id`.
    fn cancel_task<'a>(
        &'a self,
        task_id: &'a str,
        reason: Option<String>,
    ) -> A2aBoxFuture<'a, Result<A2aTask, String>>;
}

/// Serves `GET /.well-known/agent.json` advertising `LegionCode`'s A2A Agent Card.
pub(crate) async fn handle_agent_card(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let host_origin = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .map_or_else(
            || "http://127.0.0.1:3773".to_owned(),
            |h| format!("http://{h}"),
        );
    let card = json!({
        "name": ACTIVE_BRAND.product_name,
        "description": "Four-Layer Harness & Loop Workbench coding agent runtime with Control Contracts, Autonomy Modes, and Sandboxed Verification.",
        "url": format!("{host_origin}/a2a"),
        "version": env!("CARGO_PKG_VERSION"),
        "protocolVersion": "0.2.1",
        "environmentId": state.descriptor.environment_id,
        "authentication": { "schemes": ["Bearer"] },
        "defaultInputModes": ["text/plain", "application/json"],
        "defaultOutputModes": ["text/plain", "application/json"],
        "capabilities": {
            "streaming": false,
            "pushNotifications": false,
            "stateTransitionHistory": true,
            "controlContract": true,
            "autonomyModes": ["manual", "assist", "delegate", "automate"],
            "sandboxedWorker": true,
            "sandboxBackends": ["bwrap", "seatbelt", "docker", "copy"],
            "humanGates": [
                "auth",
                "payments",
                "permissions",
                "destructive_migrations",
                "delivery_ship",
                "codify_promote"
            ]
        },
        "skills": [
            {
                "id": "control-contract-loop",
                "name": "Bounded Control Contract Execution",
                "description": "Executes scoped Planner -> Generator -> Evaluator tasks with protected verification.inputs."
            },
            {
                "id": "harness-verification",
                "name": "Dual Computational & Inferential Sensors",
                "description": "Runs deterministic typecheck/lint/canary checks alongside fresh-context review."
            }
        ]
    });
    (StatusCode::OK, Json(card)).into_response()
}

/// Serves authenticated `POST /a2a` JSON-RPC 2.0 requests (`tasks/send`, `tasks/get`, `tasks/cancel`).
pub(crate) async fn handle_a2a_post(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let principal = match authenticate_headers(&state.runtime_http, &headers) {
        Ok(p) => p,
        Err(err) => return map_auth_err(err),
    };

    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return a2a_rpc_err(StatusCode::BAD_REQUEST, &Value::Null, -32700, "Parse error");
    };
    let id = payload.get("id").cloned().unwrap_or(Value::Null);
    let method = payload.get("method").and_then(Value::as_str).unwrap_or("");
    let params = payload.get("params").cloned().unwrap_or_else(|| json!({}));

    let (required_scope, is_mutation) = match method {
        "tasks/get" | "tasks/status" => (EnvironmentScope::OrchestrationRead, false),
        "tasks/send" | "message/send" | "tasks/cancel" => {
            (EnvironmentScope::OrchestrationOperate, true)
        }
        _ => {
            return a2a_rpc_err(
                StatusCode::OK,
                &id,
                -32601,
                &format!("Unsupported A2A method: {method}"),
            );
        }
    };
    if let Err(err) = authorize_scopes(&principal, &[required_scope], is_mutation) {
        return map_auth_err(err);
    }

    let backend = AppA2aBackend { state: &state };
    let res = match method {
        "tasks/send" | "message/send" => backend.submit_task(&params).await,
        "tasks/get" | "tasks/status" => match extract_task_id(&params) {
            Ok(tid) => backend.get_task(&tid).await,
            Err(msg) => Err(msg),
        },
        "tasks/cancel" => match extract_task_id(&params) {
            Ok(tid) => {
                let reason = params
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                backend.cancel_task(&tid, reason).await
            }
            Err(msg) => Err(msg),
        },
        _ => Err("Unsupported method".to_owned()),
    };

    match res {
        Ok(task) => (
            StatusCode::OK,
            Json(json!({ "jsonrpc": "2.0", "id": id, "result": task })),
        )
            .into_response(),
        Err(msg) => a2a_rpc_err(StatusCode::OK, &id, -32001, &msg),
    }
}

fn extract_task_id(params: &Value) -> Result<String, String> {
    params
        .get("id")
        .or_else(|| params.get("taskId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "Missing required `id` parameter.".to_owned())
}

pub(super) fn extract_prompt_text(params: &Value) -> Result<String, String> {
    if let Some(parts) = params.pointer("/message/parts").and_then(Value::as_array) {
        let joined: Vec<&str> = parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !joined.is_empty() {
            return Ok(joined.join("\n"));
        }
    }
    params
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "Missing task `message.parts[].text` or `prompt`.".to_owned())
}

fn map_auth_err(err: ServerRuntimeError) -> Response {
    match err {
        ServerRuntimeError::Forbidden(msg) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "forbidden", "message": msg })),
        )
            .into_response(),
        other => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized", "message": other.to_string() })),
        )
            .into_response(),
    }
}

fn a2a_rpc_err(status: StatusCode, id: &Value, code: i32, message: &str) -> Response {
    (
        status,
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        })),
    )
        .into_response()
}
