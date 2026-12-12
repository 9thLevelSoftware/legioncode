use std::sync::{Arc, Mutex};

use legion_contracts::ids::{CommandId, RunId, ThreadId};
use legion_orchestrator::outbox::{
    EffectOutboxWorker, OutboxEffect, OutboxEffectRequest, OutboxStatus, OutboxWorkerOptions,
    PendingOutboxEffect, cancel_unsettled_effects, enqueue_effects, get_effect,
};
use legion_persistence::sqlite::SqliteStore;
use tokio::sync::{Notify, mpsc};

use super::helpers::TestResult;
use super::helpers::{create_thread_cmd, new_test_orchestrator, send_message_cmd};

fn pending(id: &str, thread: &str, request: OutboxEffectRequest) -> PendingOutboxEffect {
    PendingOutboxEffect {
        id: id.to_owned(),
        command_id: CommandId::new(format!("cmd-{id}")).expect("command id"),
        thread_id: ThreadId::new(thread).expect("thread id"),
        request,
        available_at: None,
    }
}

fn start(id: &str, thread: &str) -> PendingOutboxEffect {
    pending(
        id,
        thread,
        OutboxEffectRequest::ProviderTurnStart {
            run_id: RunId::new(format!("run-{id}")).expect("run id"),
        },
    )
}

#[test]
fn cancellation_matches_multiple_threads_and_effect_types() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let now = "2026-11-20T00:00:00.000Z";
    enqueue_effects(
        conn,
        &[start("a", "one"), start("b", "two"), start("c", "three")],
        now,
    )?;
    let cancelled = cancel_unsettled_effects(
        conn,
        &[ThreadId::new("one")?, ThreadId::new("two")?],
        &["provider-turn.start", "provider-turn.restart"],
        "stopped",
        now,
    )?;
    assert_eq!(cancelled.len(), 2);
    assert_eq!(
        get_effect(conn, "a")?.map(|e| e.status),
        Some(OutboxStatus::Cancelled)
    );
    assert_eq!(
        get_effect(conn, "b")?.map(|e| e.status),
        Some(OutboxStatus::Cancelled)
    );
    assert_eq!(
        get_effect(conn, "c")?.map(|e| e.status),
        Some(OutboxStatus::Pending)
    );
    Ok(())
}

#[tokio::test]
async fn interrupt_cancels_unclaimed_start_in_the_same_transaction() -> TestResult {
    use legion_contracts::orchestration::{
        DispatchMode, OrchestrationCommand, RunInterruptCommand,
    };

    let orch = new_test_orchestrator()?;
    orch.dispatch_now(&create_thread_cmd("create", "thread", "project", "Test")?)
        .await?;
    let started = orch
        .dispatch_now(&send_message_cmd(
            "start",
            "thread",
            "message",
            "Go",
            DispatchMode::StartImmediately,
        )?)
        .await?;
    let effect = started
        .outcome
        .events
        .iter()
        .find_map(|event| match &event.event.payload {
            legion_contracts::orchestration::DomainEventPayload::RunUpdated { run, .. } => {
                Some(run.id.clone())
            }
            _ => None,
        })
        .ok_or("missing run")?;
    orch.dispatch_now(&OrchestrationCommand::RunInterrupt(RunInterruptCommand {
        command_id: CommandId::new("stop")?,
        thread_id: ThreadId::new("thread")?,
        run_id: effect,
        hold_queue: None,
        reason: None,
    }))
    .await?;
    let conn = orch.sink().db().lock().map_err(|e| e.to_string())?;
    let status: String = conn.query_row(
        "SELECT status FROM orchestration_v2_effect_outbox WHERE effect_type = 'provider-turn.start'",
        [], |row| row.get(0),
    )?;
    assert_eq!(status, "cancelled");
    Ok(())
}

#[tokio::test]
async fn independent_turns_and_control_effects_run_while_a_turn_is_blocked() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let release = Arc::new(Notify::new());
    let release_turn = Arc::clone(&release);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let worker = EffectOutboxWorker::spawn(
        Arc::clone(&db),
        move |effect: OutboxEffect| {
            let tx = tx.clone();
            let release = Arc::clone(&release_turn);
            async move {
                tx.send(effect.id.clone()).map_err(|e| e.to_string())?;
                if effect.id == "blocked" {
                    release.notified().await;
                }
                Ok::<(), String>(())
            }
        },
        OutboxWorkerOptions::default(),
    );
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        enqueue_effects(
            &conn,
            &[start("blocked", "one")],
            "2026-11-20T00:00:00.000Z",
        )?;
    }
    worker.notify_available();
    assert_eq!(rx.recv().await.as_deref(), Some("blocked"));
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        enqueue_effects(
            &conn,
            &[
                start("next", "one"),
                start("independent", "two"),
                pending(
                    "steer",
                    "one",
                    OutboxEffectRequest::ProviderTurnSteer {
                        run_id: Some(RunId::new("run-blocked")?),
                        message_id: legion_contracts::ids::MessageId::new("message-steer")?,
                        model_selection: None,
                    },
                ),
            ],
            "2026-11-20T00:00:00.000Z",
        )?;
    }
    worker.notify_available();
    let mut concurrent = vec![
        rx.recv().await.ok_or("missing independent effect")?,
        rx.recv().await.ok_or("missing steer")?,
    ];
    concurrent.sort();
    assert_eq!(concurrent, vec!["independent", "steer"]);
    release.notify_one();
    assert_eq!(rx.recv().await.as_deref(), Some("next"));
    assert_eq!(worker.drain().await?.completed, 4);
    worker.shutdown().await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn delayed_retry_wakes_without_an_unrelated_commit() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let worker = EffectOutboxWorker::spawn(
        Arc::clone(&db),
        move |effect: OutboxEffect| {
            let tx = tx.clone();
            async move {
                tx.send(effect.attempt_count).map_err(|e| e.to_string())?;
                if effect.attempt_count == 1 {
                    Err("transient".to_owned())
                } else {
                    Ok(())
                }
            }
        },
        OutboxWorkerOptions {
            retry_delay_ms: 1_000,
            ..OutboxWorkerOptions::default()
        },
    );
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        enqueue_effects(&conn, &[start("retry", "one")], "2026-11-20T00:00:00.000Z")?;
    }
    worker.notify_available();
    assert_eq!(worker.drain().await?.failed_attempts, 1);
    assert_eq!(rx.recv().await, Some(1));
    tokio::time::advance(std::time::Duration::from_millis(1_000)).await;
    assert_eq!(rx.recv().await, Some(2));
    assert_eq!(worker.drain().await?.completed, 1);
    worker.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn held_queue_requires_explicit_resume_and_can_start_selected_run() -> TestResult {
    use legion_contracts::orchestration::{
        DispatchMode, OrchestrationCommand, RunInterruptCommand, RunStatus,
    };
    let orch = new_test_orchestrator()?;
    let thread = ThreadId::new("held")?;
    orch.dispatch_now(&create_thread_cmd(
        "held-create",
        "held",
        "project",
        "Held",
    )?)
    .await?;
    orch.dispatch_now(&send_message_cmd(
        "held-start",
        "held",
        "first",
        "First",
        DispatchMode::StartImmediately,
    )?)
    .await?;
    for (cmd, msg) in [("queue-one", "second"), ("queue-two", "third")] {
        orch.dispatch_now(&send_message_cmd(
            cmd,
            "held",
            msg,
            msg,
            DispatchMode::QueueAfterActive,
        )?)
        .await?;
    }
    let runs = orch.load_thread_state(&thread)?.runs;
    orch.dispatch_now(&OrchestrationCommand::RunInterrupt(RunInterruptCommand {
        command_id: CommandId::new("held-stop")?,
        thread_id: thread.clone(),
        run_id: runs[0].id.clone(),
        hold_queue: Some(true),
        reason: None,
    }))
    .await?;
    assert!(
        orch.pop_next_queued_run(
            &CommandId::new("no-auto")?,
            &thread,
            "2026-11-20T00:00:00.000Z"
        )
        .await
        .is_err()
    );
    orch.dispatch_now(&OrchestrationCommand::QueuedRunStart {
        command_id: CommandId::new("selected")?,
        thread_id: thread.clone(),
        run_id: runs[2].id.clone(),
    })
    .await?;
    let state = orch.load_thread_state(&thread)?;
    assert_eq!(state.runs[2].status, RunStatus::Running);
    assert_eq!(state.runs[1].queue_held, Some(true));
    orch.dispatch_now(&OrchestrationCommand::QueueResume {
        command_id: CommandId::new("resume")?,
        thread_id: thread.clone(),
    })
    .await?;
    let state = orch.load_thread_state(&thread)?;
    assert_eq!(state.runs[1].queue_held, Some(false));
    assert_eq!(state.runs[1].status, RunStatus::Queued);
    Ok(())
}
