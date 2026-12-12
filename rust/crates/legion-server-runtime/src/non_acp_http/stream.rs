//! Incremental HTTP provider frames and live approval responses.

use super::{HttpStreamState, approvals};
use crate::error::ServerRuntimeError;
use crate::non_acp_turn_sink::apply_non_acp_update;
use crate::turn_events::commit_runtime_events;
use futures_util::StreamExt;
use legion_providers::non_acp::sse::SseStreamParser;
use legion_providers::non_acp::{NonAcpParseError, NonAcpTurnUpdate};

pub(super) async fn consume_sse_response<F>(
    state: &mut HttpStreamState<'_>,
    resp: reqwest::Response,
    parse_fn: F,
    model_name: &str,
) -> Result<(), ServerRuntimeError>
where
    F: Fn(&str) -> Result<Vec<NonAcpTurnUpdate>, NonAcpParseError>,
{
    let mut parser = SseStreamParser::new();
    let mut byte_stream = resp.bytes_stream();
    let mut subscriber = Some(state.sink.pubsub().subscribe());
    loop {
        let deadline = state.ctx.stream_deadline();
        let chunk = tokio::select! {
            () = crate::stream_coalescer::wait(deadline) => {
                crate::stream_coalescer::flush(state.sink, state.ctx)?;
                continue;
            }
            event = crate::approvals::next_event(&mut subscriber) => {
                if let Some(event) = event
                    && let legion_contracts::orchestration::DomainEventPayload::RuntimeRequestUpdated(request) = &event.event.payload
                {
                    approvals::respond(state, request).await?;
                }
                continue;
            },
            chunk = byte_stream.next() => chunk,
        };
        let Some(chunk_res) = chunk else { break };
        let chunk = chunk_res.map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
        let frames = parser
            .push_bytes(&chunk)
            .map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
        for frame in frames {
            if frame.is_done {
                return Ok(());
            }
            let updates =
                parse_fn(&frame.data).map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
            emit_http_updates(state, updates, model_name).await?;
            if state.summary.terminal_seen {
                return Ok(());
            }
        }
    }
    let tail_frames = parser
        .finish()
        .map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
    for frame in tail_frames {
        if frame.is_done {
            return Ok(());
        }
        let updates =
            parse_fn(&frame.data).map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
        emit_http_updates(state, updates, model_name).await?;
    }
    Ok(())
}

async fn emit_http_updates(
    state: &mut HttpStreamState<'_>,
    updates: Vec<NonAcpTurnUpdate>,
    model_name: &str,
) -> Result<(), ServerRuntimeError> {
    let now_iso = crate::outbox_state::utc_now_iso();
    let mut batch = Vec::new();
    for upd in updates {
        if let NonAcpTurnUpdate::PermissionRequested {
            request_id,
            tool_name,
            detail,
        } = &upd
        {
            approvals::request(state, request_id, tool_name, detail).await?;
            continue;
        }
        batch.extend(apply_non_acp_update(
            state.ctx,
            state.summary,
            upd,
            &now_iso,
            model_name,
        )?);
    }
    if !batch.is_empty() {
        commit_runtime_events(
            state.sink,
            &state.input.run.thread_id,
            "runtime.http-provider.stream",
            &now_iso,
            batch,
            Vec::new(),
        )?;
    }
    Ok(())
}
