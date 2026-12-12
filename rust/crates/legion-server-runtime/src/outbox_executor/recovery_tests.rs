use crate::{
    RuntimeOutboxExecutor, TurnEmitContext,
    approvals::{ApprovalPrompt, begin},
};
use legion_contracts::ids::{CommandId, ProviderDriverKind, ProviderSessionId, ProviderThreadId};
use legion_contracts::orchestration::{DomainEventPayload, Run, RunStatus};
use legion_orchestrator::{Orchestrator, sink::CommitCommandInput};
use legion_persistence::sqlite::SqliteStore;
use serde_json::json;
use std::sync::Arc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn restart_expires_live_approval_and_holds_followups() -> TestResult {
    let orch = Arc::new(Orchestrator::from_sqlite_store(
        SqliteStore::open_in_memory()?,
    ));
    let run: Run = serde_json::from_value(
        json!({"id":"run-recover", "threadId":"thread-recover", "ordinal":1,
        "providerInstanceId":"codex", "modelSelection":{"instanceId":"codex","model":"fixture"},
        "providerThreadId":null,"userMessageId":"user-recover","rootNodeId":"node-recover",
        "activeAttemptId":null,"status":"running","requestedAt":"2026-12-12T00:00:00.000Z"}),
    )?;
    let now = "2026-12-12T00:00:00.000Z";
    let mut ctx = TurnEmitContext::new(
        &run,
        ProviderDriverKind::new("codex")?,
        ProviderSessionId::new("session-recover")?,
        ProviderThreadId::new("native-recover")?,
        now.to_owned(),
        1,
    )?;
    let mut queued = run.clone();
    queued.id = legion_contracts::ids::RunId::new("queued-recover")?;
    queued.status = RunStatus::Queued;
    queued.ordinal = 2;
    queued.queue_position = Some(Some(1));
    let mut events = ctx.build_start_events(&run, None, now)?;
    events.push(ctx.wrap_event(
        now,
        DomainEventPayload::RunUpdated {
            event_type: "run.created".to_owned(),
            run: Box::new(queued),
        },
    )?);
    orch.sink().commit_command(&CommitCommandInput {
        command_id: CommandId::new("seed-recovery")?,
        command_type: "fixture".to_owned(),
        thread_id: run.thread_id.clone(),
        actor_kind: "provider".to_owned(),
        causation_event_id: None,
        correlation_id: None,
        now_iso: now.to_owned(),
        outbox_effects: Vec::new(),
        events,
    })?;
    let approval = begin(
        orch.sink(),
        &mut ctx,
        ApprovalPrompt {
            native_id: "native-request",
            kind: "command",
            title: "Run command?".to_owned(),
            options: None,
        },
    )?
    .ok_or("pending approval")?;
    {
        let conn = orch.sink().db().lock().map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO orchestration_v2_effect_outbox (effect_id, command_id, thread_id, effect_type, payload_json, status, attempt_count, available_at, created_at, updated_at, lease_owner) VALUES ('old-start','seed-recovery','thread-recover','provider-turn.start','{\"type\":\"provider-turn.start\",\"runId\":\"run-recover\"}','running',1,?1,?1,?1,'old-process')", [now])?;
    }
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&orch));
    executor.recover_queued_runs().await?;
    executor.recover_queued_runs().await?;
    let state = orch.load_thread_state(&run.thread_id)?;
    assert_eq!(
        state.runtime_requests[&approval.request.id].status,
        "expired"
    );
    assert_eq!(state.runs[0].status, RunStatus::Interrupted);
    assert_eq!(state.runs[1].status, RunStatus::Queued);
    assert_eq!(state.runs[1].queue_held, Some(true));
    let conn = orch.sink().db().lock().map_err(|e| e.to_string())?;
    let status: String = conn.query_row(
        "SELECT status FROM orchestration_v2_effect_outbox WHERE effect_id = 'old-start'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(status, "cancelled");
    let item_status: String = conn.query_row(
        "SELECT status FROM orchestration_v2_projection_turn_items WHERE type = 'approval_request'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(item_status, "cancelled");
    Ok(())
}
