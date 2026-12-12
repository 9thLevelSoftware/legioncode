//! Helper routines split out of `ws::other_streams` to keep modules concise.

use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::StreamContext;
use crate::serve::rpc::git_stacked_action::{
    run_stacked_action_with_progress, stacked_action_phases,
};

pub(super) async fn stream_git_stacked_action(ctx: &StreamContext, payload: Value) -> RpcExit {
    let action_id = payload
        .get("actionId")
        .and_then(Value::as_str)
        .unwrap_or("action-1")
        .to_owned();
    let cwd = payload
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or(".")
        .to_owned();
    let action = payload
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("commit")
        .to_owned();
    let phases = stacked_action_phases(&payload);
    let _ = ctx
        .send_chunk(json!({
            "actionId": action_id,
            "cwd": cwd,
            "action": action,
            "kind": "action_started",
            "phases": phases,
        }))
        .await;

    let (tx, mut rx) = mpsc::unbounded_channel();
    let runner = run_stacked_action_with_progress(payload, Some(tx));
    tokio::pin!(runner);
    let (res, failed_phase) = loop {
        tokio::select! {
            chunk = rx.recv(), if !rx.is_closed() => {
                if let Some(c) = chunk {
                    let _ = ctx
                        .send_chunk(json!({
                            "actionId": action_id,
                            "cwd": cwd,
                            "action": action,
                            "kind": "phase_started",
                            "phase": c.phase,
                            "label": c.label,
                        }))
                        .await;
                }
            }
            done = &mut runner => {
                while let Ok(c) = rx.try_recv() {
                    let _ = ctx
                        .send_chunk(json!({
                            "actionId": action_id,
                            "cwd": cwd,
                            "action": action,
                            "kind": "phase_started",
                            "phase": c.phase,
                            "label": c.label,
                        }))
                        .await;
                }
                break done;
            }
        }
    };

    match res {
        RpcExit::Success { value } => {
            let _ = ctx
                .send_chunk(json!({
                    "actionId": action_id,
                    "cwd": cwd,
                    "action": action,
                    "kind": "action_finished",
                    "result": value,
                }))
                .await;
        }
        RpcExit::Failure { cause } => {
            let msg = cause
                .first()
                .and_then(|c| match c {
                    RpcCauseReason::Fail { error } => error
                        .get("detail")
                        .or_else(|| error.get("message"))
                        .and_then(Value::as_str),
                    RpcCauseReason::Die { defect } => defect.as_str(),
                    RpcCauseReason::Interrupt { .. } => Some("Interrupted"),
                })
                .unwrap_or("Git action failed");
            let _ = ctx
                .send_chunk(json!({
                    "actionId": action_id,
                    "cwd": cwd,
                    "action": action,
                    "kind": "action_failed",
                    "phase": failed_phase,
                    "message": msg,
                }))
                .await;
        }
    }
    RpcExit::Success { value: Value::Null }
}

pub(super) fn load_scheduled_tasks_json(conn: &rusqlite::Connection) -> Result<Vec<Value>, String> {
    let mut statement = conn
        .prepare("SELECT task_id FROM scheduled_tasks ORDER BY created_at,task_id")
        .map_err(|e| e.to_string())?;
    let ids = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    ids.iter()
        .map(|id| {
            legion_server_runtime::scheduled_tasks::ScheduledTaskService::load_task(conn, id)?
                .ok_or_else(|| "Scheduled task disappeared during snapshot".to_owned())
        })
        .collect()
}
