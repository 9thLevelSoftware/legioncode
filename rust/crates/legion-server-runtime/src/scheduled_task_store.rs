//! SQL boundaries for durable scheduled-task occurrences and settlement.

use jiff::{Timestamp, tz::TimeZone};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::scheduled_task_schedule;
use crate::scheduled_tasks::ScheduledTaskService;

pub(crate) fn set_enabled(
    service: &ScheduledTaskService,
    id: &str,
    enabled: bool,
) -> Result<Value, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let task = read_task(&tx, id)?.ok_or("Scheduled task not found")?;
    let next = if enabled {
        ScheduledTaskService::next_run_at(&task["schedule"])?
    } else {
        None
    };
    tx.execute(
        "UPDATE scheduled_tasks SET enabled=?2,next_run_at=?3,updated_at=?4 WHERE task_id=?1",
        params![id, enabled, next, crate::outbox_state::utc_now_iso()],
    )
    .map_err(|e| e.to_string())?;
    let task = read_task(&tx, id)?.ok_or("Scheduled task not found")?;
    tx.commit().map_err(|e| e.to_string())?;
    service.notify_changed();
    Ok(task)
}

pub(crate) fn delete(service: &ScheduledTaskService, id: &str) -> Result<(), String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM scheduled_tasks WHERE task_id=?1", [id])
        .map_err(|e| e.to_string())?;
    tx.execute("UPDATE scheduled_task_executions SET status='failed',error='Scheduled task was deleted' WHERE task_id=?1 AND status='launching'",[id]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    service.notify_changed();
    Ok(())
}

pub(crate) fn read_task(conn: &Connection, id: &str) -> Result<Option<Value>, String> {
    let mut task:Option<Value>=conn.query_row("SELECT task_id,title,prompt,enabled,schedule_json,project_id,thread_id,workspace_strategy_json,model_selection_json,runtime_mode,interaction_mode,created_by,creation_source,created_at,updated_at,next_run_at,last_run_at,last_run_status,last_run_error,run_count,thread_mode FROM scheduled_tasks WHERE task_id=?1",[id],|r| {
        let parse=|i| -> rusqlite::Result<Value> { let text:String=r.get(i)?;serde_json::from_str(&text).map_err(|e|rusqlite::Error::FromSqlConversionFailure(i,rusqlite::types::Type::Text,Box::new(e))) };
        Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"prompt":r.get::<_,String>(2)?,"enabled":r.get::<_,bool>(3)?,"schedule":parse(4)?,"projectId":r.get::<_,String>(5)?,"threadId":r.get::<_,Option<String>>(6)?,"workspaceStrategy":parse(7)?,"modelSelection":parse(8)?,"runtimeMode":r.get::<_,String>(9)?,"interactionMode":r.get::<_,String>(10)?,"createdBy":r.get::<_,String>(11)?,"creationSource":r.get::<_,String>(12)?,"createdAt":r.get::<_,String>(13)?,"updatedAt":r.get::<_,String>(14)?,"nextRunAt":r.get::<_,Option<String>>(15)?,"lastRunAt":r.get::<_,Option<String>>(16)?,"lastRunStatus":r.get::<_,String>(17)?,"lastRunError":r.get::<_,Option<String>>(18)?,"runCount":r.get::<_,i64>(19)?,"threadMode":r.get::<_,String>(20)?}))
    }).optional().map_err(|e|e.to_string())?;
    if let Some(value) = task.as_mut() {
        let (token, secret): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT webhook_token,webhook_secret FROM scheduled_tasks WHERE task_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if value["schedule"]["type"] == "webhook"
            && let Some(token) = token
        {
            let mut url =
                reqwest::Url::parse("https://local.invalid").map_err(|e| e.to_string())?;
            url.path_segments_mut()
                .map_err(|()| "Invalid webhook URL")?
                .extend(["api", "hooks", id, &token]);
            value["webhook"] = json!({"path":url.path(),"url":null,"hasSecret":secret.is_some()});
        }
    }
    Ok(task)
}

pub(crate) fn claim(
    service: &ScheduledTaskService,
    task: &Value,
    occurrence: &str,
    prompt: Option<&str>,
) -> Result<Option<(String, Value)>, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let id = task["id"].as_str().ok_or("Missing task id")?;
    let mut current = read_task(&tx, id)?.ok_or("Scheduled task was deleted")?;
    if current["createdAt"] != task["createdAt"] {
        return Err("Scheduled task was replaced before execution".into());
    }
    if occurrence.starts_with("webhook:")
        && (current["enabled"] != true || current["schedule"]["type"] != "webhook")
    {
        return Err("Scheduled webhook was paused or changed trigger before execution".into());
    }
    let existing:Option<(String,String,String)>=tx.query_row("SELECT execution_id,status,task_json FROM scheduled_task_executions WHERE occurrence_key=?1",[occurrence],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|e|e.to_string())?;
    if let Some((execution, status, raw)) = existing {
        return if status == "launching" {
            Ok(Some((
                execution,
                serde_json::from_str(&raw).map_err(|e| e.to_string())?,
            )))
        } else {
            Ok(None)
        };
    }
    let now = Timestamp::now();
    let now_iso = now.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    if occurrence.starts_with("timer:") {
        let Some(at) = current["nextRunAt"].as_str() else {
            return Ok(None);
        };
        if current["enabled"] != true
            || occurrence != format!("timer:{id}:{at}")
            || at.parse::<Timestamp>().map_err(|e| e.to_string())? > now
        {
            return Ok(None);
        }
        let next = scheduled_task_schedule::next(&current["schedule"], now, &TimeZone::system())?;
        let overdue = current["schedule"]["type"] == "fixed_time"
            && now.as_millisecond()
                - at.parse::<Timestamp>()
                    .map_err(|e| e.to_string())?
                    .as_millisecond()
                > 600_000;
        let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduled_task_executions WHERE task_id=?1 AND status IN ('launching','running'))",[id],|r|r.get(0)).map_err(|e|e.to_string())?;
        tx.execute(
            "UPDATE scheduled_tasks SET next_run_at=?2,updated_at=?3 WHERE task_id=?1",
            params![id, next, now_iso],
        )
        .map_err(|e| e.to_string())?;
        if overdue || busy {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(None);
        }
    }
    let bound = current["threadId"]
        .as_str()
        .filter(|_| current["threadMode"] != "new_thread");
    let exists = if let Some(thread) = bound {
        tx.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_threads WHERE thread_id=?1 AND project_id=?2 AND deleted_at IS NULL AND archived_at IS NULL)",params![thread,current["projectId"].as_str()],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?
    } else {
        false
    };
    if bound.is_some() && !exists {
        return Err("Bound scheduled-task thread is unavailable in its project".into());
    }
    let thread = bound.map_or_else(|| format!("thread-{}", Uuid::new_v4()), str::to_owned);
    current["executionThreadId"] = json!(thread);
    current["executionUsesExisting"] = json!(exists);
    if let Some(text) = prompt {
        current["prompt"] = json!(text);
    }
    let execution = Uuid::new_v4().to_string();
    tx.execute("INSERT INTO scheduled_task_executions(execution_id,task_id,occurrence_key,command_id,thread_id,status,created_at,updated_at,task_json) VALUES(?1,?2,?3,?4,?5,'launching',?6,?6,?7)",params![execution,id,occurrence,format!("scheduled:{execution}"),thread,now_iso,current.to_string()]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some((execution, current)))
}

pub(crate) fn record_launch(
    service: &ScheduledTaskService,
    execution: &str,
    task: &Value,
    result: Result<&str, &str>,
) -> Result<(), String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let now = crate::outbox_state::utc_now_iso();
    let (run, error, status) = match result {
        Ok(run) => (Some(run), None, "running"),
        Err(error) => (None, Some(error), "failed"),
    };
    let changed=tx.execute("UPDATE scheduled_task_executions SET run_id=?2,status=?3,error=?4,updated_at=?5 WHERE execution_id=?1 AND status='launching'",params![execution,run,status,error,now]).map_err(|e|e.to_string())?;
    if changed > 0 {
        tx.execute("UPDATE scheduled_tasks SET last_run_at=CASE WHEN ?2='running' THEN ?3 ELSE last_run_at END,last_run_status=?2,last_run_error=?4,run_count=run_count+CASE WHEN ?2='running' THEN 1 ELSE 0 END,updated_at=?3,thread_id=CASE WHEN thread_mode!='new_thread' AND ?2='running' THEN ?5 ELSE thread_id END WHERE task_id=?1 AND created_at=?6",params![task["id"].as_str(),status,now,error,task["executionThreadId"].as_str(),task["createdAt"].as_str()]).map_err(|e|e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn reconcile(service: &ScheduledTaskService) -> Result<(), String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut query=tx.prepare("SELECT e.execution_id,e.task_id,r.status,json_extract(r.payload_json,'$.error') FROM scheduled_task_executions e JOIN orchestration_v2_projection_runs r ON r.run_id=e.run_id WHERE e.status='running' AND r.status IN ('completed','failed','cancelled','interrupted','rolled_back')").map_err(|e|e.to_string())?;
    let settled = query
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(query);
    for (execution, task, status, error) in &settled {
        let status = if status == "completed" {
            "succeeded"
        } else {
            "failed"
        };
        tx.execute("UPDATE scheduled_task_executions SET status=?2,error=?3,updated_at=?4 WHERE execution_id=?1",params![execution,status,error,crate::outbox_state::utc_now_iso()]).map_err(|e|e.to_string())?;
        tx.execute("UPDATE scheduled_tasks SET last_run_status=?2,last_run_error=?3 WHERE task_id=?1 AND created_at=(SELECT json_extract(task_json,'$.createdAt') FROM scheduled_task_executions WHERE execution_id=?4) AND ?4=(SELECT execution_id FROM scheduled_task_executions WHERE task_id=?1 ORDER BY rowid DESC LIMIT 1)",params![task,status,error,execution]).map_err(|e|e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    if !settled.is_empty() {
        service.notify_changed();
    }
    Ok(())
}

pub(crate) fn pending(service: &ScheduledTaskService) -> Result<Vec<(String, Value)>, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let mut q=conn.prepare("SELECT execution_id,task_json FROM scheduled_task_executions WHERE status='launching' ORDER BY rowid").map_err(|e|e.to_string())?;
    q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .map(|row| {
            let (id, raw) = row.map_err(|e| e.to_string())?;
            Ok((id, serde_json::from_str(&raw).map_err(|e| e.to_string())?))
        })
        .collect()
}

pub(crate) fn next_due(service: &ScheduledTaskService) -> Result<Option<i64>, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let at: Option<String> = conn
        .query_row(
        "SELECT next_run_at FROM scheduled_tasks WHERE enabled=1 AND next_run_at IS NOT NULL ORDER BY julianday(next_run_at) LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional().map_err(|e| e.to_string())?.flatten();
    let task = at
        .map(|s| {
            s.parse::<Timestamp>()
                .map(Timestamp::as_millisecond)
                .map_err(|e| e.to_string())
        })
        .transpose()?;
    let webhook: Option<i64> = conn
        .query_row(
            "SELECT MIN(due_at) FROM scheduled_task_webhook_pending WHERE state='pending'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(task.into_iter().chain(webhook).min())
}

pub(crate) fn pending_webhooks(
    service: &ScheduledTaskService,
) -> Result<Vec<(String, Value, Value)>, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let mut query=conn.prepare("SELECT delivery_id,task_json,request_json FROM scheduled_task_webhook_pending WHERE state='pending' AND due_at<=?1 ORDER BY due_at LIMIT 64").map_err(|e|e.to_string())?;
    query
        .query_map([Timestamp::now().as_millisecond()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .map(|row| {
            let (id, task, request) = row.map_err(|e| e.to_string())?;
            Ok((
                id,
                serde_json::from_str(&task).map_err(|e| e.to_string())?,
                serde_json::from_str(&request).map_err(|e| e.to_string())?,
            ))
        })
        .collect()
}

pub(crate) fn settle_webhook(
    service: &ScheduledTaskService,
    delivery: &str,
    result: Result<(), &str>,
) -> Result<(), String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let error = result.err();
    tx.execute(
        "UPDATE scheduled_task_webhook_pending SET state=?2 WHERE delivery_id=?1",
        params![
            delivery,
            if error.is_some() {
                "failed"
            } else {
                "completed"
            }
        ],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("UPDATE scheduled_task_webhook_deliveries SET outcome=?2,error=?3 WHERE delivery_id IN(SELECT value FROM json_each((SELECT delivery_ids_json FROM scheduled_task_webhook_pending WHERE delivery_id=?1)))",params![delivery,if error.is_some(){"dispatch_failed"}else{"accepted"},error]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    service.notify_changed();
    Ok(())
}

pub(crate) fn due(service: &ScheduledTaskService) -> Result<Vec<(String, String)>, String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let mut q=conn.prepare("SELECT task_id,next_run_at FROM scheduled_tasks WHERE enabled=1 AND next_run_at IS NOT NULL AND julianday(next_run_at)<=julianday(?1) ORDER BY julianday(next_run_at) LIMIT 64").map_err(|e|e.to_string())?;
    q.query_map([crate::outbox_state::utc_now_iso()], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())
}

pub(crate) fn reschedule_failed(
    service: &ScheduledTaskService,
    id: &str,
    previous: &str,
    error: &str,
) -> Result<(), String> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|e| e.to_string())?;
    let task = read_task(&conn, id)?;
    if let Some(task) = task {
        let next = ScheduledTaskService::next_run_at(&task["schedule"])
            .ok()
            .flatten();
        conn.execute("UPDATE scheduled_tasks SET next_run_at=?3,last_run_status='failed',last_run_error=?4,updated_at=?5 WHERE task_id=?1 AND next_run_at=?2",params![id,previous,next,error,crate::outbox_state::utc_now_iso()]).map_err(|e|e.to_string())?;
    }
    service.notify_changed();
    Ok(())
}
