//! Recorded Codex app-server traffic, replayed through the parser and the turn sink.

use std::collections::BTreeMap;

use legion_contracts::ids::{ProviderDriverKind, ProviderSessionId, ProviderThreadId};
use legion_contracts::orchestration::{DomainEventPayload, Run};
use legion_providers::non_acp::{CodexAppServerCodec, NonAcpTurnUpdate};
use legion_server_runtime::non_acp_turn_sink::{NonAcpStreamSummary, apply_non_acp_update};
use legion_server_runtime::turn_events::TurnEmitContext;
use serde_json::{Value, json};

type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

const STARTED_AT: &str = "2026-12-25T10:00:00.000Z";
const STREAM_AT: &str = "2026-12-25T10:00:05.000Z";

fn codex_run() -> Res<Run> {
    Ok(serde_json::from_value(json!({
        "id": "run-1", "threadId": "thread-1", "ordinal": 1,
        "providerInstanceId": "codex",
        "modelSelection": { "instanceId": "codex", "model": "model" },
        "providerThreadId": null, "userMessageId": "message-1", "rootNodeId": "node-1",
        "activeAttemptId": null, "status": "running", "requestedAt": STARTED_AT
    }))?)
}

fn turn_context(run: &Run) -> Res<TurnEmitContext> {
    Ok(TurnEmitContext::new(
        run,
        ProviderDriverKind::new("codex")?,
        ProviderSessionId::new("session-1")?,
        ProviderThreadId::new("provider-thread-1")?,
        STARTED_AT.to_owned(),
        1,
    )?)
}

fn saved_items(ctx: &mut TurnEmitContext, updates: Vec<NonAcpTurnUpdate>) -> Res<Vec<Value>> {
    let mut summary = NonAcpStreamSummary::default();
    let mut items = BTreeMap::new();
    for update in updates {
        for event in apply_non_acp_update(ctx, &mut summary, update, STREAM_AT, "model")? {
            if let DomainEventPayload::TurnItemUpdated(item) = event.payload {
                items.insert(item.base.ordinal, serde_json::to_value(&item)?);
            }
        }
    }
    Ok(items.into_values().collect())
}

#[test]
fn command_output_updates_the_command_that_printed_it() -> Res {
    let mut codec = CodexAppServerCodec::new();
    let mut updates = codec.push_bytes(include_bytes!("fixtures/codex-command-output.jsonl"))?;
    updates.extend(codec.finish()?);
    let items = saved_items(&mut turn_context(&codex_run()?)?, updates)?;
    let seen: Vec<_> = items
        .iter()
        .map(|item| {
            (
                item["toolName"].as_str(),
                item["status"].as_str(),
                item["input"]["command"].as_str(),
                item["output"]["aggregatedOutput"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                Some("commandExecution"),
                Some("completed"),
                Some("cat README.md"),
                Some("one\r\ntwo\r\nthree\r\n")
            ),
            (
                Some("commandExecution"),
                Some("failed"),
                Some("cat MISSING.md"),
                Some("not found\r\n")
            ),
        ]
    );
    Ok(())
}

#[test]
fn a_repeated_tool_start_updates_the_same_item() -> Res {
    let start = |input_json| NonAcpTurnUpdate::ToolCallStarted {
        call_id: "call-1".to_owned(),
        name: "Read".to_owned(),
        input_json,
    };
    let items = saved_items(
        &mut turn_context(&codex_run()?)?,
        vec![start(json!({})), start(json!({ "path": "README.md" }))],
    )?;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["input"]["path"], "README.md");
    Ok(())
}
