//! Read-time repair of turn items that earlier servers saved wrongly.
//!
//! Codex command output used to be saved as one running tool per printed piece, and the command's
//! completion landed on the last piece. Readers get the command back, with its output and status.
//! The sender's own messages were saved without the timeline row that shows them.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::decider::own_messages::message_item_id;
use crate::projections::ProjectionError;
use crate::projections::wire_thread::query_json_rows;

const OUTPUT_PIECES: [&str; 2] = [
    "item/commandExecution/outputDelta",
    "item/fileChange/outputDelta",
];

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn is_output_piece(item: &Value) -> bool {
    text(item, "toolName").is_some_and(|name| OUTPUT_PIECES.contains(&name))
}

fn is_open_codex_call(item: &Value) -> bool {
    text(item, "status") == Some("running")
        && matches!(
            text(item, "toolName"),
            Some("commandExecution" | "fileChange")
        )
}

/// The status an open call takes once the run that owned its process has ended.
fn ended_status(run_status: &str) -> Option<&'static str> {
    match run_status {
        "completed" | "waiting" => Some("completed"),
        "failed" => Some("failed"),
        "interrupted" | "rolled_back" => Some("interrupted"),
        "cancelled" => Some("cancelled"),
        _ => None,
    }
}

pub(crate) fn repair_saved_turn_items(runs: &[Value], items: Vec<Value>) -> Vec<Value> {
    if !items
        .iter()
        .any(|item| is_output_piece(item) || is_open_codex_call(item))
    {
        return items;
    }
    let ended_runs: HashMap<&str, &'static str> = runs
        .iter()
        .filter_map(|run| Some((text(run, "id")?, ended_status(text(run, "status")?)?)))
        .collect();
    let (pieces, mut kept): (Vec<Value>, Vec<Value>) = items.into_iter().partition(is_output_piece);
    let endings: HashMap<(&str, &str), &Value> = pieces
        .iter()
        .filter_map(|piece| {
            let output = piece.get("output")?;
            let call = text(output, "id").or_else(|| text(output, "itemId"))?;
            Some(((text(piece, "runId")?, call), piece))
        })
        .collect();
    for item in &mut kept {
        if !is_open_codex_call(item) {
            continue;
        }
        let Some(run_id) = text(item, "runId") else {
            continue;
        };
        let call = item.get("input").and_then(|input| text(input, "id"));
        let ending = call.and_then(|call| endings.get(&(run_id, call)).copied());
        let updates = if let Some(ending) = ending {
            json!({
                "status": ending["status"], "output": ending["output"],
                "completedAt": ending["completedAt"], "updatedAt": ending["updatedAt"]
            })
        } else if let Some(status) = ended_runs.get(run_id) {
            json!({ "status": status, "completedAt": item["updatedAt"] })
        } else {
            continue;
        };
        if let (Some(target), Value::Object(updates)) = (item.as_object_mut(), updates) {
            target.extend(updates);
        }
    }
    kept
}

/// Adds the row for each sent message that has none, where the conversation had it.
pub(crate) fn add_missing_own_messages(
    runs: &[Value],
    messages: &[Value],
    mut items: Vec<Value>,
) -> Vec<Value> {
    let shown: HashSet<&str> = items
        .iter()
        .filter_map(|item| text(item, "messageId"))
        .collect();
    let missing: Vec<&Value> = messages
        .iter()
        .filter(|message| {
            text(message, "role") == Some("user")
                && message.get("notification").is_none_or(Value::is_null)
                && text(message, "id").is_some_and(|id| !shown.contains(id))
        })
        .collect();
    if missing.is_empty() {
        return items;
    }
    let runs_by_id: HashMap<&str, &Value> = runs
        .iter()
        .filter_map(|run| Some((text(run, "id")?, run)))
        .collect();
    let mut last_rows = BTreeMap::new();
    for item in &items {
        if let Some(run) = text(item, "runId").and_then(|id| runs_by_id.get(id)) {
            let last = last_rows.entry(ordinal(run)).or_insert(0);
            *last = ordinal(item).max(*last);
        }
    }
    let added: Vec<Value> = missing
        .into_iter()
        .filter_map(|message| {
            let run = *runs_by_id.get(text(message, "runId")?)?;
            // A message still waiting, or withdrawn before its turn, was never part of the chat.
            let started = text(run, "startedAt").is_some()
                || !matches!(text(run, "status"), Some("queued" | "cancelled"));
            started.then(|| own_message_item(message, run, &last_rows, &items))
        })
        .collect();
    items.extend(added);
    items.sort_by(|left, right| {
        ordinal(left)
            .cmp(&ordinal(right))
            .then_with(|| text(left, "id").cmp(&text(right, "id")))
    });
    items
}

fn ordinal(value: &Value) -> u64 {
    value.get("ordinal").and_then(Value::as_u64).unwrap_or(0)
}

fn own_message_item(
    message: &Value,
    run: &Value,
    last_rows: &BTreeMap<u64, u64>,
    items: &[Value],
) -> Value {
    let run_ordinal = ordinal(run);
    let sent_at = message["createdAt"].as_str().unwrap_or("");
    let starts_turn = text(run, "userMessageId") == text(message, "id");
    // Sharing the previous row's ordinal is enough: this id sorts after a provider's.
    let earlier_runs = last_rows.range(..run_ordinal).map(|(_, last)| *last);
    let same_run = items
        .iter()
        .filter(|item| {
            text(item, "runId") == text(run, "id")
                && text(item, "updatedAt").is_some_and(|at| at <= sent_at)
        })
        .map(ordinal);
    let last_row = earlier_runs.max().unwrap_or(0);
    let previous = if starts_turn {
        last_row
    } else {
        same_run.max().unwrap_or(0).max(last_row)
    };
    let mut item = json!({
        "id": message_item_id(sent_at, text(message, "id").unwrap_or("")),
        "threadId": message["threadId"], "runId": run["id"], "nodeId": null,
        "providerThreadId": null, "providerTurnId": null, "nativeItemRef": null,
        "parentItemId": null, "ordinal": previous, "status": "completed", "title": null,
        "startedAt": sent_at, "completedAt": sent_at, "updatedAt": sent_at,
        "type": "user_message", "messageId": message["id"],
        "inputIntent": if starts_turn { "turn_start" } else { "steer" },
        "text": message["text"], "createdBy": message["createdBy"],
        "creationSource": message.get("creationSource").cloned().unwrap_or_else(|| json!("web")),
        "attachments": message.get("attachments").cloned().unwrap_or_else(|| json!([])),
    });
    if let Some(target) = item.as_object_mut() {
        if run["freshContext"] == true {
            target.insert("freshContext".to_owned(), json!(true));
        }
        for key in [
            "scheduledTaskId",
            "senderThreadId",
            "linkedSender",
            "idleCompaction",
            "workflowScript",
            "context",
        ] {
            if let Some(value) = message.get(key).filter(|value| !value.is_null()) {
                target.insert(key.to_owned(), value.clone());
            }
        }
    }
    item
}

/// Loads one turn item in full, repaired like the thread that lists it.
pub fn query_wire_turn_item(
    conn: &Connection,
    thread_id: &str,
    item_id: &str,
) -> Result<Option<Value>, ProjectionError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM orchestration_v2_projection_turn_items
             WHERE thread_id = ?1 AND turn_item_id = ?2",
            params![thread_id, item_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let item: Value =
        serde_json::from_str(&raw).map_err(|e| ProjectionError::Codec(e.to_string()))?;
    if !is_open_codex_call(&item) {
        return Ok(Some(item));
    }
    let runs = query_json_rows(
        conn,
        "SELECT payload_json FROM orchestration_v2_projection_runs WHERE thread_id = ?1",
        thread_id,
    )?;
    let items = query_json_rows(
        conn,
        "SELECT payload_json FROM orchestration_v2_projection_turn_items WHERE thread_id = ?1",
        thread_id,
    )?;
    Ok(repair_saved_turn_items(&runs, items)
        .into_iter()
        .find(|item| text(item, "id") == Some(item_id)))
}
