//! Durable acceptance of scheduled-task webhooks before execution.

use axum::{
    Json,
    body::Bytes,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use jiff::Timestamp;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

use super::{
    constant_time_eq_bytes,
    webhook_request::{WebhookData, verify},
};
use crate::http_api::RuntimeHttpState;

pub(super) fn deliver(
    state: &Arc<RuntimeHttpState>,
    method: &Method,
    uri: &Uri,
    id: &str,
    token: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response {
    let result = accept(state, method, uri, id, token, headers, body);
    let (status, outcome, value) = match result {
        Ok(result) => result,
        Err(error) => {
            eprintln!("Scheduled webhook acceptance failed: {error}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "dispatch_failed",
                json!({"error":"persistence_failed"}),
            )
        }
    };
    if let Some(service) = state.scheduled_tasks.get() {
        service.notify_changed();
    }
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        "x-legioncode-hook-outcome",
        HeaderValue::from_static(outcome),
    );
    response
}

type Accepted = (StatusCode, &'static str, Value);

fn accept(
    state: &RuntimeHttpState,
    method: &Method,
    uri: &Uri,
    id: &str,
    token: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Accepted, String> {
    if state
        .managed_policy
        .as_ref()
        .and_then(|p| p.limits.as_ref())
        .is_some_and(|p| p.webhook_tasks == Some(false))
    {
        return Ok((
            StatusCode::FORBIDDEN,
            "blocked_by_policy",
            json!({"error":"blocked_by_policy"}),
        ));
    }
    if state.scheduled_tasks.get().is_none() {
        return Ok((
            StatusCode::SERVICE_UNAVAILABLE,
            "dispatch_failed",
            json!({"error":"scheduler_unavailable"}),
        ));
    }
    let conn = state.db().lock().map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let Some(task) = crate::scheduled_tasks::ScheduledTaskService::load_task(&tx, id)? else {
        return Ok((
            StatusCode::NOT_FOUND,
            "not_found",
            json!({"error":"not_found"}),
        ));
    };
    let (expected, secret): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT webhook_token,webhook_secret FROM scheduled_tasks WHERE task_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if task["schedule"]["type"] != "webhook"
        || !expected
            .is_some_and(|expected| constant_time_eq_bytes(expected.as_bytes(), token.as_bytes()))
    {
        return Ok((
            StatusCode::UNAUTHORIZED,
            "invalid_credential",
            json!({"error":"invalid_credential"}),
        ));
    }
    let now = Timestamp::now();
    let now_iso = now.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let schedule = &task["schedule"];
    let signature_verified = verify(&schedule["signature"], secret.as_deref(), headers, body);
    let delivery = Uuid::new_v4().to_string();
    let data = WebhookData::new(method.as_str(), headers, uri, body);
    let (prompt, missing) = data.render(task["prompt"].as_str().unwrap_or(""), Some(&delivery));
    let mut outcome = "accepted";
    let mut status = StatusCode::ACCEPTED;
    if task["enabled"] != true {
        outcome = "disabled";
        status = StatusCode::CONFLICT;
    } else if schedule["signature"].is_object() && !signature_verified {
        outcome = "rejected_signature";
        status = StatusCode::UNAUTHORIZED;
    } else if !data.matches(&schedule["filters"]) {
        outcome = "filtered";
        status = StatusCode::OK;
    } else if let Some(age) = schedule["maxDeliveryAgeMinutes"].as_i64()
        && headers
            .get("x-legioncode-relay-received-at")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<Timestamp>().ok())
            .is_some_and(|at| {
                now.as_millisecond().saturating_sub(at.as_millisecond())
                    > age.saturating_mul(60_000)
            })
    {
        outcome = "expired";
        status = StatusCode::OK;
    }
    let (due, coalesce) = deduplicate(
        &tx,
        &QueueInput {
            id,
            schedule,
            data: &data,
            delivery: &delivery,
            prompt: &prompt,
            now,
            now_iso: &now_iso,
            headers,
        },
        &mut outcome,
        &mut status,
    )?;
    tx.execute("INSERT INTO scheduled_task_webhook_deliveries(delivery_id,task_id,received_at,method,query,headers_json,body,body_bytes,body_truncated,outcome,signature_verified,missing_fields_json,rendered_prompt,error) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,0,?9,?10,?11,?12,NULL)",params![delivery,id,now_iso,method.as_str(),data.query,data.headers.to_string(),String::from_utf8_lossy(body).as_ref(),i64::try_from(body.len()).map_err(|e|e.to_string())?,outcome,signature_verified,json!(missing).to_string(),legion_orchestrator::scheduled_tasks::truncate_webhook_delivery_prompt(&prompt)]).map_err(|e|e.to_string())?;
    if outcome == "accepted" {
        tx.execute("INSERT INTO scheduled_task_webhook_pending(delivery_id,task_id,coalesce_key,due_at,state,task_json,request_json,delivery_ids_json) VALUES(?1,?2,?3,?4,'pending',?5,?6,?7)",params![delivery,id,coalesce,due,task.to_string(),json!({"prompt":prompt}).to_string(),json!([delivery]).to_string()]).map_err(|e|e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok((status, outcome, json!({"deliveryId":delivery})))
}

struct QueueInput<'a> {
    id: &'a str,
    schedule: &'a Value,
    data: &'a WebhookData,
    delivery: &'a str,
    prompt: &'a str,
    now: Timestamp,
    now_iso: &'a str,
    headers: &'a HeaderMap,
}
fn deduplicate(
    tx: &rusqlite::Connection,
    input: &QueueInput<'_>,
    outcome: &mut &'static str,
    status: &mut StatusCode,
) -> Result<(i64, String), String> {
    let QueueInput {
        id,
        schedule,
        data,
        delivery,
        prompt,
        now,
        now_iso,
        headers,
    } = *input;
    let relay = headers
        .get("x-legioncode-relay-delivery-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty());
    if *outcome == "accepted"
        && let Some(relay) = relay
    {
        let count=tx.execute("INSERT OR IGNORE INTO scheduled_task_webhook_relay_deliveries(relay_delivery_id,task_id,seen_at) VALUES(?1,?2,?3)",params![format!("{id}:{relay}"),id,now_iso]).map_err(|e|e.to_string())?;
        if count == 0 {
            *outcome = "duplicate";
            *status = StatusCode::OK;
        }
    }
    if *outcome == "accepted"
        && let Some(template) = schedule["dedupe"]["replayKey"].as_str()
    {
        let (key, missing) = data.render(template, None);
        if !missing.is_empty() || key.is_empty() {
            return Err("Replay key references missing webhook fields".into());
        }
        tx.execute(
            "DELETE FROM scheduled_task_webhook_replay_keys WHERE expires_at<=?1",
            [now.as_millisecond()],
        )
        .map_err(|e| e.to_string())?;
        let inserted=tx.execute("INSERT OR IGNORE INTO scheduled_task_webhook_replay_keys(task_id,replay_key,delivery_id,expires_at) VALUES(?1,?2,?3,?4)",params![id,key,delivery,now.as_millisecond()+86_400_000]).map_err(|e|e.to_string())?;
        if inserted == 0 {
            *outcome = "duplicate";
            *status = StatusCode::OK;
        }
    }
    let mut due = now.as_millisecond();
    let mut coalesce = delivery.to_owned();
    if *outcome == "accepted"
        && let Some(template) = schedule["dedupe"]["coalesceKey"].as_str()
    {
        let (key, missing) = data.render(template, None);
        if !missing.is_empty() || key.is_empty() {
            return Err("Coalesce key references missing webhook fields".into());
        }
        coalesce = key;
        due = due.saturating_add(
            schedule["dedupe"]["coalesceWindowSeconds"]
                .as_i64()
                .unwrap_or(120)
                .clamp(10, 3600)
                * 1000,
        );
        let previous:Option<(String,String)>=tx.query_row("SELECT delivery_id,delivery_ids_json FROM scheduled_task_webhook_pending WHERE task_id=?1 AND coalesce_key=?2 AND state='pending' ORDER BY rowid LIMIT 1",params![id,coalesce],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|e.to_string())?;
        if let Some((prior, raw)) = previous {
            let mut ids: Vec<String> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            ids.push(delivery.to_owned());
            tx.execute("UPDATE scheduled_task_webhook_pending SET request_json=?2,delivery_ids_json=?3 WHERE delivery_id=?1",params![prior,json!({"prompt":prompt}).to_string(),json!(ids).to_string()]).map_err(|e|e.to_string())?;
            *outcome = "coalesced";
        }
    }
    Ok((due, coalesce))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduled_tasks::ScheduledTaskService;
    use legion_orchestrator::Orchestrator;
    use legion_persistence::sqlite::SqliteStore;

    #[test]
    fn authenticated_delivery_is_durable_deduplicated_and_rejects_failed_persistence() {
        let store = SqliteStore::open_in_memory().expect("database");
        let orchestrator = Arc::new(Orchestrator::from_sqlite_store(store));
        let state =
            RuntimeHttpState::new(Arc::clone(orchestrator.sink().db()), std::env::temp_dir());
        assert!(
            state
                .scheduled_tasks
                .set(Arc::new(ScheduledTaskService::new(
                    Arc::clone(&orchestrator),
                    std::env::temp_dir(),
                    None
                )))
                .is_ok()
        );
        {
            let conn = state.db().lock().expect("database");
            conn.execute("INSERT INTO scheduled_tasks(task_id,title,prompt,enabled,schedule_json,project_id,workspace_strategy_json,model_selection_json,runtime_mode,interaction_mode,created_by,creation_source,created_at,updated_at,last_run_status,run_count,webhook_token,webhook_secret) VALUES('hook','Hook','Process {{body.action}}',1,?1,'project','{}','{}','approval-required','default','user','web','2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z','never',0,'token','signing-secret')",[json!({"type":"webhook","signature":{"header":"x-signature","encoding":"hex","prefix":"sha256="},"filters":[{"path":"body.action","op":"equals","value":"opened"}]}).to_string()]).expect("task");
        }
        let uri: Uri = "/api/hooks/hook/token".parse().expect("uri");
        let body = Bytes::from_static(b"{\"action\":\"opened\"}");
        let mut headers = HeaderMap::new();
        let request = |id, token, headers: &HeaderMap| {
            accept(&state, &Method::POST, &uri, id, token, headers, &body)
        };
        headers.insert(
            "x-legioncode-relay-delivery-id",
            HeaderValue::from_static("relay-1"),
        );
        assert_eq!(
            request("missing", "token", &headers).expect("missing").0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            request("hook", "wrong", &headers).expect("wrong token").0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            request("hook", "token", &headers).expect("unsigned").1,
            "rejected_signature"
        );
        let signature = hex::encode(super::super::hmac_sha256(b"signing-secret", &body));
        headers.insert(
            "x-signature",
            HeaderValue::from_str(&format!("sha256={signature}")).expect("header"),
        );
        let (_, outcome, payload) = request("hook", "token", &headers).expect("accept");
        assert_eq!(outcome, "accepted");
        assert_eq!(
            request("hook", "token", &headers).expect("duplicate").1,
            "duplicate"
        );
        {
            let conn = state.db().lock().expect("database");
            let pending: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM scheduled_task_webhook_pending",
                    [],
                    |r| r.get(0),
                )
                .expect("pending");
            assert_eq!(pending, 1);
            let (missing,prompt):(String,String)=conn.query_row("SELECT missing_fields_json,rendered_prompt FROM scheduled_task_webhook_deliveries WHERE delivery_id=?1",[payload["deliveryId"].as_str().expect("id")],|r|Ok((r.get(0)?,r.get(1)?))).expect("delivery");
            assert_eq!(missing, "[]");
            assert!(prompt.contains("opened"));
            conn.execute_batch("CREATE TRIGGER fail_delivery BEFORE INSERT ON scheduled_task_webhook_deliveries BEGIN SELECT RAISE(ABORT,'disk failure'); END;").expect("failure injection");
        }
        headers.insert(
            "x-legioncode-relay-delivery-id",
            HeaderValue::from_static("relay-2"),
        );
        assert!(request("hook", "token", &headers).is_err());
        let conn = state.db().lock().expect("database");
        let consumed:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM scheduled_task_webhook_relay_deliveries WHERE relay_delivery_id='hook:relay-2')",[],|r|r.get(0)).expect("rollback");
        assert!(!consumed);
        conn.execute(
            "UPDATE scheduled_tasks SET webhook_token='new-token',enabled=0 WHERE task_id='hook'",
            [],
        )
        .expect("rotate");
        drop(conn);
        assert_eq!(
            request("hook", "token", &headers).expect("revoked").0,
            StatusCode::UNAUTHORIZED
        );
    }
}
