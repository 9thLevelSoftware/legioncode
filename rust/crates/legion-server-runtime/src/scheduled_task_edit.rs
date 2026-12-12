//! Atomic scheduled-task edits and command receipts.

use crate::outbox_state::utc_now_iso;
use crate::scheduled_task_store::read_task as read_task_row;
use crate::scheduled_tasks::ScheduledTaskService;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertTaskPayload {
    require_existing: Option<bool>,
    unbind_thread: Option<bool>,
    command_id: Option<String>,
    #[serde(alias = "id")]
    task_id: Option<String>,
    title: String,
    prompt: String,
    enabled: Option<bool>,
    schedule: Value,
    project_id: String,
    thread_id: Option<String>,
    workspace_strategy: Option<Value>,
    model_selection: Value,
    runtime_mode: Option<String>,
    interaction_mode: Option<String>,
    thread_mode: Option<String>,
}

pub(crate) fn upsert(service: &ScheduledTaskService, mut payload: Value) -> Result<Value, String> {
    payload.sort_all_objects();
    let request_json = format!("{:x}", Sha256::digest(payload.to_string().as_bytes()));
    let mut req: UpsertTaskPayload = serde_json::from_value(payload).map_err(|e| e.to_string())?;
    ScheduledTaskService::next_run_at(&req.schedule)?;
    let now = utc_now_iso();
    let task_id = req
        .task_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| format!("sched-{}", Uuid::new_v4()), str::to_owned);
    let enabled = req.enabled.unwrap_or(true);
    let is_webhook = req.schedule["type"] == "webhook";
    if req.schedule["signature"].get("secretRef").is_some() {
        return Err("This server requires the webhook signing secret directly.".into());
    }
    let signature_secret = req
        .schedule
        .get_mut("signature")
        .and_then(Value::as_object_mut)
        .and_then(|signature| signature.remove("secret"))
        .and_then(|s| s.as_str().map(str::to_owned));
    let new_token = format!("wh_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let ws_json = serde_json::to_string(
        &req.workspace_strategy
            .take()
            .unwrap_or_else(|| json!({ "type": "root", "branch": null })),
    )
    .unwrap_or_else(|_| "{}".to_owned());
    let ms_json = serde_json::to_string(&req.model_selection).unwrap_or_else(|_| "{}".to_owned());
    let runtime_mode = req
        .runtime_mode
        .take()
        .unwrap_or_else(|| "approval-required".to_owned());
    let interaction_mode = req
        .interaction_mode
        .take()
        .unwrap_or_else(|| "default".to_owned());
    let requested_thread_mode = req.thread_mode.take();
    if requested_thread_mode
        .as_deref()
        .is_some_and(|mode| !matches!(mode, "new_thread" | "continue" | "fresh_session"))
    {
        return Err("Unsupported scheduled-task thread mode.".into());
    }
    let thread_mode = requested_thread_mode.clone().unwrap_or_else(|| {
        if req.thread_id.is_some() {
            "continue".to_owned()
        } else {
            "new_thread".to_owned()
        }
    });
    let next_run_at = if enabled {
        ScheduledTaskService::next_run_at(&req.schedule)?
    } else {
        None
    };

    commit_edit(
        service,
        PreparedTask {
            req,
            task_id,
            enabled,
            is_webhook,
            signature_secret,
            new_token,
            ws_json,
            ms_json,
            runtime_mode,
            interaction_mode,
            requested_thread_mode,
            thread_mode,
            next_run_at,
            request_json,
            now,
        },
    )
}

struct PreparedTask {
    req: UpsertTaskPayload,
    task_id: String,
    enabled: bool,
    is_webhook: bool,
    signature_secret: Option<String>,
    new_token: String,
    ws_json: String,
    ms_json: String,
    runtime_mode: String,
    interaction_mode: String,
    requested_thread_mode: Option<String>,
    thread_mode: String,
    next_run_at: Option<String>,
    request_json: String,
    now: String,
}

fn commit_edit(service: &ScheduledTaskService, prepared: PreparedTask) -> Result<Value, String> {
    let PreparedTask {
        mut req,
        task_id,
        enabled,
        is_webhook,
        signature_secret,
        new_token,
        ws_json,
        ms_json,
        runtime_mode,
        interaction_mode,
        requested_thread_mode,
        thread_mode,
        next_run_at,
        request_json,
        now,
    } = prepared;
    let guard = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let conn = &*guard;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let conn = &tx;
    if let Some(command) = req.command_id.as_deref() {
        let receipt: Option<(String,String)> = conn.query_row("SELECT request_json,response_json FROM scheduled_task_mutation_receipts WHERE command_id=?1",[command],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|e.to_string())?;
        if let Some((original, response)) = receipt {
            if original != request_json {
                return Err(String::from(
                    "Command ID was already used for a different task edit.",
                ));
            }
            return serde_json::from_str(&response).map_err(|e| e.to_string());
        }
    }
    let existing = read_task_row(conn, &task_id)?;
    let secret = merge_webhook_settings(
        conn,
        &mut req,
        existing.as_ref(),
        &task_id,
        signature_secret.as_deref(),
    )?;
    let schedule_json = req.schedule.to_string();
    if req.require_existing == Some(true) && existing.is_none() {
        return Err(String::from(
            "Scheduled task was deleted and cannot be recreated by an edit.",
        ));
    }
    let thread_mode = requested_thread_mode
        .as_deref()
        .or_else(|| existing.as_ref().and_then(|t| t["threadMode"].as_str()))
        .unwrap_or(&thread_mode);
    let bound = req.thread_id.as_deref().or_else(|| {
        existing
            .as_ref()
            .filter(|t| t["projectId"] == req.project_id)
            .and_then(|t| t["threadId"].as_str())
    });
    let bound = if req.unbind_thread == Some(true) || thread_mode == "new_thread" {
        None
    } else {
        bound
    };
    persist_row(
        conn,
        &RowPayload {
            task_id: &task_id,
            req: &req,
            enabled,
            schedule_json: &schedule_json,
            workspace: &ws_json,
            model: &ms_json,
            runtime: &runtime_mode,
            interaction: &interaction_mode,
            now: &now,
            next: next_run_at.as_deref(),
            thread_mode,
            thread_id: bound,
            token: if is_webhook {
                Some(new_token.as_str())
            } else {
                None
            },
            secret: secret.as_deref(),
            is_webhook,
        },
    )?;
    let task = read_task_row(conn, &task_id)?
        .ok_or_else(|| String::from("Saved scheduled task could not be reloaded."))?;
    let value = json!({ "task": task });
    if let Some(command) = req.command_id.as_deref() {
        conn.execute("INSERT INTO scheduled_task_mutation_receipts(command_id,request_json,response_json) VALUES(?1,?2,?3)",params![command,request_json,value.to_string()]).map_err(|e|e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(value)
}

fn merge_webhook_settings(
    conn: &rusqlite::Connection,
    req: &mut UpsertTaskPayload,
    existing: Option<&Value>,
    task_id: &str,
    signature_secret: Option<&str>,
) -> Result<Option<String>, String> {
    if req.schedule["type"] == "webhook"
        && req.schedule.get("signature").is_none()
        && let Some(signature) = existing.and_then(|t| t["schedule"].get("signature"))
    {
        req.schedule["signature"] = signature.clone();
    }
    if req.schedule["type"] == "webhook" {
        for key in ["filters", "dedupe", "maxDeliveryAgeMinutes"] {
            if req.schedule.get(key).is_none()
                && let Some(value) = existing.and_then(|task| task["schedule"].get(key))
            {
                req.schedule[key] = value.clone();
            }
        }
    }
    let stored_secret: Option<String> = conn
        .query_row(
            "SELECT webhook_secret FROM scheduled_tasks WHERE task_id=?1",
            [task_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    let secret = if req.schedule["type"] == "webhook" && req.schedule["signature"].is_object() {
        signature_secret.or(stored_secret.as_deref())
    } else {
        None
    };
    if req.schedule["signature"].is_object() && secret.is_none() {
        return Err(String::from(
            "Webhook signature verification requires a signing secret.",
        ));
    }
    Ok(secret.map(str::to_owned))
}

struct RowPayload<'a> {
    task_id: &'a str,
    req: &'a UpsertTaskPayload,
    enabled: bool,
    schedule_json: &'a str,
    workspace: &'a str,
    model: &'a str,
    runtime: &'a str,
    interaction: &'a str,
    now: &'a str,
    next: Option<&'a str>,
    thread_mode: &'a str,
    thread_id: Option<&'a str>,
    token: Option<&'a str>,
    secret: Option<&'a str>,
    is_webhook: bool,
}
fn persist_row(conn: &rusqlite::Connection, row: &RowPayload<'_>) -> Result<(), String> {
    conn.execute(
            "INSERT INTO scheduled_tasks (
               task_id, title, prompt, enabled, schedule_json, project_id, thread_id,
               workspace_strategy_json, model_selection_json, runtime_mode, interaction_mode,
               created_by, creation_source, created_at, updated_at, next_run_at,
               last_run_at, last_run_status, last_run_error, run_count, thread_mode, webhook_token, webhook_secret
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'user', 'web', ?12, ?12, ?13, NULL, 'never', NULL, 0, ?14, ?15, ?16)
             ON CONFLICT(task_id) DO UPDATE SET
               title = excluded.title,
               prompt = excluded.prompt,
               enabled = excluded.enabled,
               schedule_json = excluded.schedule_json,
               project_id = excluded.project_id,
               thread_id = excluded.thread_id,
               workspace_strategy_json = excluded.workspace_strategy_json,
               model_selection_json = excluded.model_selection_json,
               runtime_mode = excluded.runtime_mode,
               interaction_mode = excluded.interaction_mode,
               updated_at = excluded.updated_at,
               next_run_at = excluded.next_run_at,
               thread_mode = excluded.thread_mode,
               webhook_token = CASE WHEN ?17 THEN COALESCE(scheduled_tasks.webhook_token,excluded.webhook_token) ELSE NULL END,
               webhook_secret = excluded.webhook_secret",
            params![row.task_id,row.req.title,row.req.prompt,i64::from(row.enabled),row.schedule_json,row.req.project_id,row.thread_id,row.workspace,row.model,row.runtime,row.interaction,row.now,row.next,row.thread_mode,row.token,row.secret,row.is_webhook],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}
