use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::header::CONTENT_TYPE,
    response::IntoResponse,
    routing::{get, post},
};
use futures_util::StreamExt;
use legion_contracts::ids::{CommandId, ThreadId};
use legion_contracts::orchestration::{
    DomainEventPayload, OrchestrationCommand, RunInterruptCommand, RunStatus,
};
use legion_server_runtime::ProviderDriverMode;
use serde_json::json;
use tokio::sync::Notify;

use super::{
    TestResult, dispatch_thread_turn, has_assistant_message_containing, make_orchestrator,
    worker_opts,
};

pub(super) async fn approve_requests(
    orchestrator: &legion_orchestrator::Orchestrator,
    events: &mut legion_orchestrator::sink::EventSubscriber,
    count: usize,
) -> TestResult {
    let mut approved = 0;
    while approved < count {
        let event = events.recv().await.ok_or("approval stream closed")?;
        if let DomainEventPayload::RuntimeRequestUpdated(request) = event.event.payload
            && request.status == "pending"
        {
            assert!(
                orchestrator
                    .load_thread_state(&event.event.thread_id)?
                    .runs
                    .iter()
                    .any(|run| run.status == RunStatus::Waiting)
            );
            orchestrator
                .dispatch_now(&OrchestrationCommand::RuntimeRequestRespond(
                    legion_contracts::orchestration::RuntimeRequestRespondCommand {
                        command_id: CommandId::new(format!("approve-{}", request.id))?,
                        thread_id: event.event.thread_id,
                        request_id: request.id,
                        decision: Some(
                            legion_contracts::orchestration::ProviderApprovalDecision::Accept,
                        ),
                        feedback: None,
                        answers: None,
                        attachments_by_question_id: None,
                    },
                ))
                .await?;
            approved += 1;
        }
    }
    Ok(())
}

async fn interrupt(
    orch: &legion_orchestrator::Orchestrator,
    thread: &ThreadId,
    hold_queue: bool,
) -> TestResult {
    let run_id = orch.load_thread_state(thread)?.runs[0].id.clone();
    orch.dispatch_now(&OrchestrationCommand::RunInterrupt(RunInterruptCommand {
        command_id: CommandId::new(format!("stop-{thread}"))?,
        thread_id: thread.clone(),
        run_id,
        reason: None,
        hold_queue: Some(hold_queue),
    }))
    .await?;
    Ok(())
}

async fn queue(
    orch: &legion_orchestrator::Orchestrator,
    thread: &ThreadId,
    id: &str,
) -> TestResult {
    let cmd: OrchestrationCommand = serde_json::from_value(json!({
        "type": "message.dispatch", "createdBy": "user", "creationSource": "web",
        "commandId": format!("queue-{id}"), "threadId": thread.as_str(),
        "messageId": format!("message-{id}"), "text": id,
        "dispatchMode": { "type": "queue_after_active" }
    }))?;
    orch.dispatch_now(&cmd).await?;
    Ok(())
}

#[tokio::test]
async fn stopped_pending_turn_never_restarts_and_queued_messages_advance() -> TestResult {
    let fx = make_orchestrator()?;
    let stopped = dispatch_thread_turn(
        &fx.orchestrator,
        "stopped",
        "devReplay",
        "showcase",
        "stopped",
    )
    .await?;
    interrupt(&fx.orchestrator, &stopped, false).await?;
    let queued =
        dispatch_thread_turn(&fx.orchestrator, "queued", "devReplay", "showcase", "first").await?;
    queue(&fx.orchestrator, &queued, "second").await?;
    queue(&fx.orchestrator, &queued, "third").await?;
    let recovery = fx.executor.clone();
    let worker = fx
        .orchestrator
        .manual_outbox_worker(fx.executor, worker_opts());
    worker.drain().await?;
    let stopped_state = fx.orchestrator.load_thread_state(&stopped)?;
    assert_eq!(stopped_state.runs[0].status, RunStatus::Interrupted);
    assert!(!has_assistant_message_containing(
        &fx.db, &stopped, "Replay"
    )?);
    let state = fx.orchestrator.load_thread_state(&queued)?;
    assert_eq!(state.runs.len(), 3);
    assert!(
        state
            .runs
            .iter()
            .all(|run| run.status == RunStatus::Completed)
    );
    queue(&fx.orchestrator, &queued, "recovered").await?;
    recovery.recover_queued_runs().await?;
    worker.drain().await?;
    let recovered = fx.orchestrator.load_thread_state(&queued)?;
    assert_eq!(recovered.runs.len(), 4);
    assert_eq!(recovered.runs[3].status, RunStatus::Completed);
    Ok(())
}

#[derive(Clone, Default)]
struct Upstream {
    prompt: Arc<Notify>,
    aborts: Arc<AtomicUsize>,
}

struct Server {
    origin: String,
    state: Upstream,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn held_body(first: &'static str) -> axum::response::Response {
    let stream = futures_util::stream::once(async move {
        Ok::<_, std::convert::Infallible>(Bytes::from_static(first.as_bytes()))
    })
    .chain(futures_util::stream::pending());
    (
        [(CONTENT_TYPE, "text/event-stream")],
        Body::from_stream(stream),
    )
        .into_response()
}

async fn upstream() -> Result<Server, Box<dyn std::error::Error>> {
    let state = Upstream::default();
    let router = Router::new()
        .route("/session", post(|| async { Json(json!({"id":"controlled"})) }))
        .route("/session/{id}/message", post(|State(state): State<Upstream>| async move {
            state.prompt.notify_one();
            Json(json!({}))
        }))
        .route("/session/{id}/abort", post(|State(state): State<Upstream>| async move {
            state.aborts.fetch_add(1, Ordering::SeqCst);
            Json(json!({}))
        }))
        .route("/event", get(|State(state): State<Upstream>| async move {
            let stream = futures_util::stream::once(async move {
                state.prompt.notified().await;
                Ok::<_, std::convert::Infallible>(Bytes::from_static(b"data: {\"type\":\"session.text.delta\",\"data\":{\"sessionID\":\"controlled\",\"delta\":\"working\"}}\n\ndata: {\"type\":\"permission.asked\",\"properties\":{\"sessionID\":\"controlled\",\"id\":\"pending\",\"permission\":\"bash\"}}\n\n"))
            }).chain(futures_util::stream::pending());
            ([(CONTENT_TYPE, "text/event-stream")], Body::from_stream(stream)).into_response()
        }))
        .route("/v1/chat/completions", post(|| async {
            held_body("data: {\"choices\":[{\"delta\":{\"content\":\"work\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"ing\"}}]}\n\n")
        }))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok(Server {
        origin,
        state,
        task,
    })
}

#[tokio::test]
async fn interrupt_cancels_silent_http_streams_and_keeps_held_followups_paused() -> TestResult {
    let server = upstream().await?;
    for kind in ["opencode", "grok"] {
        let fx = make_orchestrator()?;
        let driver = if kind == "opencode" {
            ProviderDriverMode::OpenCodeHttp {
                base_url: server.origin.clone(),
                auth_header: None,
                model: None,
            }
        } else {
            ProviderDriverMode::GrokHttp {
                endpoint_url: server.origin.clone(),
                api_key: "fixture".to_owned(),
                model: None,
            }
        };
        fx.executor.register_driver(kind, driver);
        let mut events = fx.orchestrator.subscribe();
        let thread = dispatch_thread_turn(&fx.orchestrator, kind, kind, "fixture", "start").await?;
        queue(&fx.orchestrator, &thread, kind).await?;
        let worker = fx
            .orchestrator
            .spawn_outbox_worker(fx.executor, worker_opts());
        while let Some(event) = events.recv().await {
            if matches!(&event.event.payload, DomainEventPayload::MessageUpdated(message)
                if message.role == "assistant" && message.text.contains("working"))
            {
                break;
            }
        }
        interrupt(&fx.orchestrator, &thread, true).await?;
        worker.drain().await?;
        let state = fx.orchestrator.load_thread_state(&thread)?;
        assert_eq!(state.runs[0].status, RunStatus::Interrupted);
        assert_eq!(state.runs[1].status, RunStatus::Queued);
        assert_eq!(state.runs[1].queue_held, Some(true));
        assert!(
            state
                .runtime_requests
                .values()
                .all(|request| request.status != "pending")
        );
        worker.shutdown().await?;
    }
    assert_eq!(server.state.aborts.load(Ordering::SeqCst), 1);
    Ok(())
}
