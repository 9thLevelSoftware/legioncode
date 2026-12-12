use legion_contracts::ids::RunId;
use legion_contracts::orchestration::{DomainEventPayload, RunStatus};
use legion_orchestrator::sink::{EventSink, EventSubscriber};
use legion_providers::non_acp::{NonAcpParseError, NonAcpTurnUpdate};
use serde_json::Value;

use crate::error::ServerRuntimeError;

pub(super) fn interrupted_status(
    sink: &EventSink,
    run_id: &RunId,
) -> Result<Option<RunStatus>, ServerRuntimeError> {
    let conn = sink
        .db()
        .lock()
        .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
    Ok(
        legion_orchestrator::sink::projection_apply::load_run_projection(&conn, run_id)?
            .filter(|run| matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled))
            .map(|run| run.status),
    )
}

pub(super) async fn wait_for_interrupt(
    sink: &EventSink,
    run_id: &RunId,
    subscriber: &mut EventSubscriber,
) -> Result<(), ServerRuntimeError> {
    if interrupted_status(sink, run_id)?.is_some() {
        return Ok(());
    }
    while let Some(event) = subscriber.recv().await {
        if matches!(&event.event.payload, DomainEventPayload::RunUpdated { run, .. }
            if &run.id == run_id && matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled))
        {
            return Ok(());
        }
    }
    std::future::pending().await
}

pub(super) async fn abort_opencode(
    client: &reqwest::Client,
    base: &str,
    auth: Option<&str>,
    session: &str,
) {
    let spec =
        legion_providers::non_acp::opencode_sse::build_opencode_abort_request(base, None, session);
    let mut request = client
        .post(spec.url)
        .timeout(std::time::Duration::from_secs(5));
    if let Some(auth) = auth {
        request = request.header(reqwest::header::AUTHORIZATION, auth);
    }
    let _ = request.send().await;
}

pub(super) fn parse_opencode_session_frame(
    data: &str,
    session_id: &str,
) -> Result<Vec<NonAcpTurnUpdate>, NonAcpParseError> {
    let frame: Value = serde_json::from_str(data)?;
    let Some(payload) = frame.get("data").or_else(|| frame.get("properties")) else {
        return Ok(Vec::new());
    };
    let session = [Some(payload), payload.get("part"), payload.get("info")]
        .into_iter()
        .flatten()
        .find_map(|value| {
            value
                .get("sessionID")
                .or_else(|| value.get("sessionId"))
                .and_then(Value::as_str)
        });
    if session != Some(session_id) {
        return Ok(Vec::new());
    }
    legion_providers::non_acp::opencode_sse::parse_opencode_sse_data(data)
}

pub(super) async fn finish_interrupted(
    client: &reqwest::Client,
    sink: &EventSink,
    input: &super::NonAcpHttpTurnInput,
    context: &mut crate::turn_events::TurnEmitContext,
    driver: &super::NonAcpHttpDriver,
    session_id: Option<String>,
) -> Result<(), ServerRuntimeError> {
    let status = interrupted_status(sink, &input.run.id)?.unwrap_or(RunStatus::Interrupted);
    let now = crate::outbox_state::utc_now_iso();
    let events = context.build_finish_events(&input.run, input.attempt.as_ref(), status, &now)?;
    crate::turn_events::commit_runtime_events(
        sink,
        &input.run.thread_id,
        "runtime.http-provider.interrupted",
        &now,
        events,
        Vec::new(),
    )?;
    if let (
        super::NonAcpHttpDriver::OpenCode {
            base_url,
            auth_header,
            ..
        },
        Some(session),
    ) = (driver, session_id)
    {
        abort_opencode(client, base_url, auth_header.as_deref(), &session).await;
    }
    Ok(())
}
