use crate::{TestResult, insert_project, insert_run_row, insert_thread_row, insert_turn_item_row};
use legion_orchestrator::{query_wire_thread_detail, query_wire_turn_item};
use legion_persistence::sqlite::SqliteStore;
use rusqlite::Connection;
use serde_json::{Value, json};

const AT: &str = "2026-12-25T10:00:00.000Z";

fn tool(id: &str, run: &str, ordinal: i64, status: &str, name: &str, detail: &Value) -> Value {
    let mut item = json!({
        "id": id, "threadId": "t-1", "runId": run, "ordinal": ordinal, "status": status,
        "type": "dynamic_tool", "title": name, "toolName": name, "startedAt": AT,
        "completedAt": if status == "running" { Value::Null } else { json!(AT) }, "updatedAt": AT
    });
    if let (Some(target), Some(source)) = (item.as_object_mut(), detail.as_object()) {
        target.extend(source.clone());
    }
    item
}

fn command(call: &str) -> Value {
    json!({ "input": { "type": "commandExecution", "id": call, "command": "ls" } })
}

fn seed(conn: &Connection) -> TestResult {
    insert_project(conn, "p-1", "Alpha", None)?;
    insert_thread_row(conn, "t-1", "p-1", "Saved", AT, &json!({}))?;
    insert_run_row(conn, "r-1", "t-1", 1, "completed", AT)?;
    insert_run_row(conn, "r-2", "t-1", 2, "interrupted", AT)?;
    insert_run_row(conn, "r-3", "t-1", 3, "running", AT)?;
    Ok(())
}

#[test]
fn saved_command_output_pieces_no_longer_count_as_running_tasks() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    let piece = "item/commandExecution/outputDelta";
    let output =
        json!({ "type": "commandExecution", "id": "exec-1", "aggregatedOutput": "a\nb\n" });
    for item in [
        tool(
            "start-1",
            "r-1",
            1,
            "running",
            "commandExecution",
            &command("exec-1"),
        ),
        tool(
            "piece-1",
            "r-1",
            2,
            "running",
            piece,
            &json!({ "input": { "delta": "a\n" } }),
        ),
        tool(
            "piece-2",
            "r-1",
            3,
            "completed",
            piece,
            &json!({ "input": { "delta": "b\n" }, "output": output }),
        ),
        tool(
            "start-2",
            "r-2",
            4,
            "running",
            "commandExecution",
            &command("exec-2"),
        ),
        tool(
            "other-provider",
            "r-2",
            5,
            "running",
            "Monitor",
            &json!({ "input": {} }),
        ),
        tool(
            "start-3",
            "r-3",
            6,
            "running",
            "commandExecution",
            &command("exec-3"),
        ),
    ] {
        insert_turn_item_row(conn, &item)?;
    }

    let detail = query_wire_thread_detail(conn, "t-1")?;
    let seen: Vec<_> = detail
        .projection
        .turn_items
        .iter()
        .map(|item| (item["id"].as_str(), item["status"].as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (Some("start-1"), Some("completed")),
            (Some("start-2"), Some("interrupted")),
            (Some("other-provider"), Some("running")),
            (Some("start-3"), Some("running")),
        ]
    );
    assert_eq!(detail.projection.visible_turn_items.len(), 4);
    let full = query_wire_turn_item(conn, "t-1", "start-1")?.ok_or("saved command")?;
    assert_eq!(full["output"]["aggregatedOutput"], "a\nb\n");
    assert_eq!(full["completedAt"], AT);
    Ok(())
}
