//! The person's own messages stay in the chat, in the order the conversation happened.

use legion_contracts::ids::{CommandId, RunId, ThreadId};
use legion_contracts::orchestration::{DispatchMode, InitialThreadMessage, OrchestrationCommand};
use legion_orchestrator::{Orchestrator, query_wire_thread_detail};
use rusqlite::params;
use serde_json::json;

use super::helpers::{TestResult, create_thread_cmd, new_test_orchestrator, send_message_cmd};

const THREAD: &str = "thread-own";

fn at(second: u32) -> String {
    format!("2026-12-25T10:00:{second:02}.000Z")
}

fn initial_message(id: &str, text: &str) -> Result<InitialThreadMessage, serde_json::Error> {
    serde_json::from_value(json!({ "messageId": id, "text": text, "attachments": [] }))
}

/// Saves one tool row the way a running provider does: after everything already in the thread.
fn save_agent_row(orchestrator: &Orchestrator, run: &str, id: &str, second: u32) -> TestResult {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let ordinal: i64 = conn.query_row(
        "SELECT coalesce(max(ordinal),0)+1 FROM orchestration_v2_projection_turn_items WHERE thread_id=?1",
        [THREAD],
        |row| row.get(0),
    )?;
    let item = json!({
        "id": format!("item-{id}"), "threadId": THREAD, "runId": run, "ordinal": ordinal,
        "status": "completed", "type": "dynamic_tool", "title": id, "toolName": id,
        "startedAt": at(second), "completedAt": at(second), "updatedAt": at(second)
    });
    conn.execute(
        "INSERT INTO orchestration_v2_projection_turn_items (
            turn_item_id, thread_id, run_id, ordinal, type, status, updated_at, payload_json, inline_work_output
        ) VALUES (?1, ?2, ?3, ?4, 'dynamic_tool', 'completed', ?5, ?6, 0)",
        params![format!("item-{id}"), THREAD, run, ordinal, at(second), item.to_string()],
    )?;
    Ok(())
}

fn end_run(orchestrator: &Orchestrator, run: &str) -> TestResult {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let changed = conn.execute(
        "UPDATE orchestration_v2_projection_runs SET status='completed',
           payload_json=json_set(payload_json,'$.status','completed') WHERE run_id=?1",
        [run],
    )?;
    assert_eq!(changed, 1, "{run}");
    Ok(())
}

fn chat(orchestrator: &Orchestrator) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let detail = query_wire_thread_detail(&conn, THREAD)?;
    Ok(detail
        .projection
        .visible_turn_items
        .iter()
        .map(|row| match row.item["type"].as_str() {
            Some("user_message") => format!("me: {}", row.item["text"].as_str().unwrap_or("")),
            _ => format!("agent: {}", row.item["title"].as_str().unwrap_or("")),
        })
        .collect())
}

fn forget_own_rows(orchestrator: &Orchestrator, expected: usize) -> TestResult {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let removed = conn.execute(
        "DELETE FROM orchestration_v2_projection_turn_items WHERE type='user_message'",
        [],
    )?;
    assert_eq!(removed, expected);
    Ok(())
}

async fn send(
    orchestrator: &Orchestrator,
    id: &str,
    mode: DispatchMode,
    second: u32,
) -> TestResult {
    let command = send_message_cmd(&format!("cmd-{id}"), THREAD, id, id, mode)?;
    orchestrator.dispatch_command(&command, &at(second)).await?;
    Ok(())
}

#[tokio::test]
async fn own_messages_show_for_new_followup_steer_and_queued_turns() -> TestResult {
    let orchestrator = new_test_orchestrator()?;
    let mut create = create_thread_cmd("cmd-create", THREAD, "project", "Own")?;
    if let OrchestrationCommand::ThreadCreate(create) = &mut create {
        create.initial_message = Some(initial_message("first", "first")?);
    }
    orchestrator.dispatch_command(&create, &at(1)).await?;
    save_agent_row(&orchestrator, "cmd-create-run", "one", 2)?;

    let steer = DispatchMode::SteerActive {
        target_run_id: RunId::new("cmd-create-run")?,
    };
    send(&orchestrator, "steer", steer, 3).await?;
    save_agent_row(&orchestrator, "cmd-create-run", "two", 4)?;
    send(&orchestrator, "queued", DispatchMode::QueueAfterActive, 5).await?;
    let before = ["me: first", "agent: one", "me: steer", "agent: two"];
    assert_eq!(
        chat(&orchestrator)?,
        before,
        "a waiting message is not in the chat yet"
    );

    end_run(&orchestrator, "cmd-create-run")?;
    orchestrator
        .pop_next_queued_run(&CommandId::new("cmd-pop")?, &ThreadId::new(THREAD)?, &at(6))
        .await?;
    save_agent_row(&orchestrator, "cmd-queued-run", "three", 7)?;
    end_run(&orchestrator, "cmd-queued-run")?;
    send(&orchestrator, "followup", DispatchMode::StartImmediately, 8).await?;
    let after = [&before[..], &["me: queued", "agent: three", "me: followup"]].concat();
    assert_eq!(chat(&orchestrator)?, after);

    // Chats saved by earlier servers hold the messages but no rows that show them.
    forget_own_rows(&orchestrator, 4)?;
    assert_eq!(chat(&orchestrator)?, after, "saved chats show them too");
    Ok(())
}

#[tokio::test]
async fn messages_sent_before_the_agent_answers_stay_in_order() -> TestResult {
    let orchestrator = new_test_orchestrator()?;
    let mut create = create_thread_cmd("cmd-create", THREAD, "project", "Own")?;
    if let OrchestrationCommand::ThreadCreate(create) = &mut create {
        create.initial_message = Some(initial_message("z", "z")?);
    }
    orchestrator.dispatch_command(&create, &at(1)).await?;
    for (second, id) in [(2, "y"), (3, "x")] {
        let steer = DispatchMode::SteerActive {
            target_run_id: RunId::new("cmd-create-run")?,
        };
        send(&orchestrator, id, steer, second).await?;
    }
    save_agent_row(&orchestrator, "cmd-create-run", "answer", 4)?;
    let expected = ["me: z", "me: y", "me: x", "agent: answer"];
    assert_eq!(chat(&orchestrator)?, expected);
    forget_own_rows(&orchestrator, 3)?;
    assert_eq!(chat(&orchestrator)?, expected, "saved chats too");
    Ok(())
}
