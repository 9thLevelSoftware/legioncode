//! Event-driven MCP thread completion waits.

use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

use super::queries::{evaluate_wait_wake_for_thread, read_run_output_for, run_status_for};
use super::required_str;
use crate::serve::AppState;
use crate::serve::mcp_milestones::McpCallerContext;

pub(super) async fn thread_wait(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    let thread_id = required_str(args, "threadId")?.to_owned();
    let target_run_id = args.get("runId").and_then(Value::as_str).map(str::to_owned);
    let timeout_ms = args
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(15_000)
        .clamp(1, 45_000);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut rx = state.orchestrator.subscribe();

    loop {
        let (run_id, status, output) = {
            let conn = state
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| "database mutex poisoned".to_owned())?;
            let (rid, st) = run_status_for(&conn, &thread_id, target_run_id.as_deref())?;
            let out = read_run_output_for(&conn, &thread_id, rid.as_deref());
            (rid, st, out)
        };
        if is_terminal_run_status(&status) || run_id.is_none() {
            let mut resp = json!({
                "threadId": thread_id,
                "runId": run_id,
                "status": status,
                "timedOut": false,
            });
            if let Some(val) = output
                && let Some(obj) = resp.as_object_mut()
            {
                obj.insert("output".to_owned(), val);
            }
            return Ok(resp);
        }
        let now = tokio::time::Instant::now();
        if now >= deadline
            || tokio::time::timeout(deadline - now, rx.recv())
                .await
                .is_err()
        {
            let parent_tid = caller
                .thread_id
                .as_deref()
                .or_else(|| args.get("parentThreadId").and_then(Value::as_str));
            let wake = state.orchestrator.sink().db().lock().ok().and_then(|conn| {
                evaluate_wait_wake_for_thread(
                    &conn,
                    parent_tid,
                    &thread_id,
                    run_id.as_deref(),
                    &status,
                )
            });
            let mut out = json!({
                "threadId": thread_id,
                "runId": run_id,
                "status": status,
                "timedOut": true,
            });
            if let Some(decision) = wake
                && let Some(obj) = out.as_object_mut()
            {
                obj.insert("wakesCaller".to_owned(), Value::Bool(decision.wakes_caller));
                if let Some(hint) = decision.next_hint {
                    obj.insert("nextHint".to_owned(), Value::String(hint.to_owned()));
                }
            }
            return Ok(out);
        }
    }
}

fn is_terminal_run_status(status: &str) -> bool {
    matches!(
        status,
        "completed" | "failed" | "cancelled" | "interrupted" | "rolled_back" | "idle"
    )
}
