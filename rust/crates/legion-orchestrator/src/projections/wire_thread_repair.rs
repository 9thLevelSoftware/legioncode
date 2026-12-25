//! Read-time repair of turn items that earlier servers saved wrongly.
//!
//! Codex command output used to be saved as one running tool per printed piece, and the command's
//! completion landed on the last piece. Readers get the command back, with its output and status.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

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
