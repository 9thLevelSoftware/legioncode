//! Scheduled task webhook management and MCP Apps RPC handlers.

use legion_protocol::rpc_codec::RpcExit;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::tasks_sessions_mcp::{TaskIdPayload, ensure_tasks_schema, task_err};
use super::{AppState, mcp_apps, parse_optional_payload, parse_payload, utc_now_iso, with_db};

pub(crate) fn dispatch(state: &AppState, tag: &str, payload: Value) -> RpcExit {
    match tag {
        "scheduledTasks.rotateWebhookToken" => rotate_webhook_token(state, payload),
        "scheduledTasks.listWebhookDeliveries" => list_webhook_deliveries(state, payload),
        "scheduledTasks.getWebhookDelivery" => get_webhook_delivery(state, payload),
        _ => mcp_apps::dispatch(state, tag, payload),
    }
}

fn rotate_webhook_token(state: &AppState, payload: Value) -> RpcExit {
    let req: TaskIdPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let now = utc_now_iso();
    let new_token = format!("wh_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    with_db(state, |conn| {
        ensure_tasks_schema(conn)?;
        let changed = conn
            .execute(
                "UPDATE scheduled_tasks SET webhook_token = ?1, updated_at = ?2 WHERE task_id = ?3",
                params![new_token, now, req.task_id],
            )
            .map_err(|e| task_err(&e.to_string()))?;
        if changed == 0 {
            return Err(task_err("Scheduled task not found."));
        }
        let task = read_task_row(conn, &req.task_id)?
            .ok_or_else(|| task_err("Scheduled task not found."))?;
        Ok(RpcExit::Success {
            value: json!({ "task": task }),
        })
    })
    .unwrap_or_else(|e| e)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ListDeliveriesPayload {
    #[serde(alias = "id")]
    task_id: String,
    limit: Option<usize>,
}

fn list_webhook_deliveries(state: &AppState, payload: Value) -> RpcExit {
    let req: ListDeliveriesPayload = match parse_optional_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let limit = i64::try_from(req.limit.unwrap_or(50).clamp(1, 200)).unwrap_or(50);
    with_db(state, |conn| {
        ensure_tasks_schema(conn)?;
        let mut stmt = conn
            .prepare(
                "SELECT delivery_id, task_id, received_at, method, body_bytes, outcome, signature_verified, error, headers_json, missing_fields_json
                 FROM scheduled_task_webhook_deliveries
                 WHERE task_id = ?1 ORDER BY received_at DESC LIMIT ?2",
            )
            .map_err(|e| task_err(&e.to_string()))?;
        let deliveries: Vec<Value> = stmt
            .query_map(params![req.task_id, limit], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "taskId": r.get::<_, String>(1)?,
                    "receivedAt": r.get::<_, String>(2)?,
                    "method": r.get::<_, String>(3)?,
                    "contentType": serde_json::from_str::<Value>(&r.get::<_, String>(8)?).ok().and_then(|headers|headers["content-type"].as_str().map(str::to_owned)),
                    "bodyBytes": r.get::<_, i64>(4).unwrap_or(0),
                    "outcome": r.get::<_, String>(5)?,
                    "signatureVerified": r.get::<_, i64>(6)? != 0,
                    "missingFields": serde_json::from_str::<Value>(&r.get::<_, String>(9)?).unwrap_or_else(|_|json!([])),
                    "error": r.get::<_, Option<String>>(7)?,
                }))
            })
            .and_then(Iterator::collect)
            .map_err(|e|task_err(&e.to_string()))?;
        Ok(RpcExit::Success {
            value: json!({ "deliveries": deliveries }),
        })
    })
    .unwrap_or_else(|e| e)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetDeliveryPayload {
    #[serde(alias = "id")]
    task_id: String,
    delivery_id: String,
}

fn get_webhook_delivery(state: &AppState, payload: Value) -> RpcExit {
    let req: GetDeliveryPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    with_db(state, |conn| {
        ensure_tasks_schema(conn)?;
        let row: Option<Value> = conn
            .query_row(
                "SELECT delivery_id, task_id, received_at, method, query, headers_json, body, body_bytes, body_truncated, outcome, signature_verified, rendered_prompt, error, missing_fields_json
                 FROM scheduled_task_webhook_deliveries
                 WHERE task_id = ?1 AND delivery_id = ?2",
                params![req.task_id, req.delivery_id],
                |r| {
                    let headers_str: String = r.get(5)?;
                    let headers: Value =
                        serde_json::from_str(&headers_str).unwrap_or_else(|_| json!({}));
                    Ok(json!({
                        "id": r.get::<_, String>(0)?,
                        "taskId": r.get::<_, String>(1)?,
                        "receivedAt": r.get::<_, String>(2)?,
                        "method": r.get::<_, String>(3)?,
                        "contentType": headers["content-type"],
                        "query": r.get::<_, String>(4)?,
                        "headers": headers,
                        "body": r.get::<_, String>(6)?,
                        "bodyBytes": r.get::<_, i64>(7)?,
                        "bodyTruncated": r.get::<_, i64>(8)? != 0,
                        "outcome": r.get::<_, String>(9)?,
                        "signatureVerified": r.get::<_, i64>(10)? != 0,
                        "missingFields": serde_json::from_str::<Value>(&r.get::<_, String>(13)?).unwrap_or_else(|_|json!([])),
                        "renderedPrompt": r.get::<_, Option<String>>(11)?,
                        "error": r.get::<_, Option<String>>(12)?,
                    }))
                },
            )
            .optional()
            .map_err(|e| task_err(&e.to_string()))?;
        let Some(delivery) = row else {
            return Err(task_err("Scheduled task webhook delivery not found."));
        };
        Ok(RpcExit::Success {
            value: json!({ "delivery": delivery }),
        })
    })
    .unwrap_or_else(|e| e)
}

pub(crate) fn read_task_row(conn: &Connection, task_id: &str) -> Result<Option<Value>, RpcExit> {
    legion_server_runtime::scheduled_tasks::ScheduledTaskService::load_task(conn, task_id)
        .map_err(|error| task_err(&error))
}
