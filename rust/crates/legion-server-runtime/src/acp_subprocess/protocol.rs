//! ACP initialization, session continuity and the event-driven protocol loop.

use super::{AcpLoopIo, approvals};
use crate::acp_protocol_io::{AcpIoEvent, decode_session_update, handle_agent_request_for_driver};
use crate::error::ServerRuntimeError;
use crate::managed_spec_mcp::{ManagedSpecMcp, ManagedSpecMcpLease};
use crate::turn_events::commit_runtime_events;
use legion_contracts::orchestration::{DomainEventPayload, RunStatus};
use legion_providers::acp::codec::{JsonRpcEnvelope, JsonRpcId};
use legion_providers::acp::protocol::{
    ACP_PROTOCOL_VERSION, ClientCapabilities, FileSystemCapabilities, ImplementationInfo,
    InitializeRequest, InitializeResponse, METHOD_INITIALIZE, METHOD_SESSION_NEW,
    METHOD_SESSION_PROMPT, NewSessionRequest, NewSessionResponse, PromptContentBlock,
    PromptRequest, PromptResponse, StopReason,
};
use legion_providers::drivers::antigravity::{
    antigravity_confirms_model, antigravity_model_unavailable_message,
    antigravity_model_unconfirmed_message,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

pub(super) async fn drive_acp_protocol(
    io: &mut AcpLoopIo<'_>,
    broker: Option<&ManagedSpecMcp>,
) -> Result<StopReason, ServerRuntimeError> {
    let init_req = initialize_request();
    let init_id = io.writer.send_request(METHOD_INITIALIZE, Some(&init_req))?;
    let init_resp: InitializeResponse = await_response(io, init_id, false).await?;
    if init_resp
        .agent_capabilities
        .as_ref()
        .and_then(|caps| caps.pointer("/mcpCapabilities/http"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        io.managed_mcp = broker.and_then(|broker| {
            let conn = io.sink.db().lock().ok()?;
            broker
                .lease_for_thread(&conn, io.input.run.thread_id.as_str())
                .ok()
                .flatten()
        });
    }

    let new_req = NewSessionRequest {
        cwd: io.input.workspace_root.to_string_lossy().into_owned(),
        mcp_servers: io
            .managed_mcp
            .as_ref()
            .map_or_default(|lease| vec![lease.server()]),
        meta: None,
    };
    let supports = |path: &str| {
        init_resp
            .agent_capabilities
            .as_ref()
            .and_then(|c| c.pointer(path))
            .and_then(Value::as_bool)
            == Some(true)
    };
    let resume = io
        .input
        .prompt
        .resume_id
        .clone()
        .filter(|_| supports("/loadSession"));
    let fallback = resume.is_none();
    if fallback && let Some(reason) = &io.input.prompt.fallback_error {
        return Err(ServerRuntimeError::Process(reason.clone()));
    }
    if (!io.input.prompt.images.is_empty()
        || (fallback && !io.input.prompt.fallback_images.is_empty()))
        && !supports("/promptCapabilities/image")
    {
        return Err(ServerRuntimeError::Process(
            "The ACP provider does not support image attachments".into(),
        ));
    }
    let (session_id, text) = if let Some(id) = resume {
        let mut request = serde_json::to_value(&new_req)?;
        request["sessionId"] = Value::String(id.clone());
        let load_id = io
            .writer
            .send_request(legion_providers::acp::METHOD_SESSION_LOAD, Some(&request))?;
        let _: Value = await_response(io, load_id, false).await?;
        (id, io.input.prompt.text.clone())
    } else {
        let new_id = io.writer.send_request(METHOD_SESSION_NEW, Some(&new_req))?;
        let response: NewSessionResponse = await_response(io, new_id, false).await?;
        (response.session_id, io.input.prompt.with_history())
    };
    io.ctx.native_session_id = Some(session_id.clone());
    if let Ok(mut guard) = io.acp_session_id.lock() {
        *guard = Some(session_id.clone());
    }
    if let Some(model) = io.session_model {
        select_session_model(io, &session_id, model).await?;
    }
    let mut prompt = vec![PromptContentBlock::Text { text }];
    prompt.extend(
        io.input
            .prompt
            .fallback_images
            .iter()
            .filter(|_| fallback)
            .chain(&io.input.prompt.images)
            .map(|(mime_type, data)| PromptContentBlock::Image {
                mime_type: mime_type.clone(),
                data: data.clone(),
            }),
    );
    let prompt_req = PromptRequest {
        session_id,
        prompt,
        meta: None,
    };
    let prompt_id = io
        .writer
        .send_request(METHOD_SESSION_PROMPT, Some(&prompt_req))?;
    let prompt_resp: PromptResponse = await_response(io, prompt_id, true).await?;
    Ok(prompt_resp.stop_reason)
}

/// Sets the model and requires the agent's own report of it, so a turn never runs on another one.
async fn select_session_model(
    io: &mut AcpLoopIo<'_>,
    session_id: &str,
    model: &str,
) -> Result<(), ServerRuntimeError> {
    let request = json!({"sessionId": session_id, "configId": "model", "value": model});
    let id = io
        .writer
        .send_request("session/set_config_option", Some(&request))?;
    let limit = io.session_model_timeout;
    let Ok(response) = tokio::time::timeout(limit, await_response::<Value>(io, id, false)).await
    else {
        return Err(ServerRuntimeError::ProviderNotice(
            antigravity_model_unconfirmed_message(model),
        ));
    };
    match response {
        Ok(response) if antigravity_confirms_model(&response, model) => Ok(()),
        Err(error)
            if io.interrupted.load(Ordering::SeqCst)
                || !error.to_string().contains("ACP JSON-RPC error -32602") =>
        {
            Err(error)
        }
        _ => Err(ServerRuntimeError::ProviderNotice(
            antigravity_model_unavailable_message(model),
        )),
    }
}

async fn await_response<T: DeserializeOwned>(
    io: &mut AcpLoopIo<'_>,
    expected_id: JsonRpcId,
    accept_updates: bool,
) -> Result<T, ServerRuntimeError> {
    loop {
        if io.interrupted.load(Ordering::SeqCst) {
            return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
        }
        let deadline = io.ctx.stream_deadline();
        let next = tokio::select! {
            () = crate::stream_coalescer::wait(deadline) => {
                crate::stream_coalescer::flush(io.sink, io.ctx)?;
                continue;
            }
            () = io.interrupt_notify.notified() => {
                return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
            }
            event = crate::approvals::next_event(io.sub) => {
                if let Some(event) = event {
                    match &event.event.payload {
                        DomainEventPayload::RunUpdated { run, .. }
                            if run.id == io.input.run.id && matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled) => {
                                let _ = io.registry.interrupt_matching(&io.input.run.thread_id, Some(&io.input.run.id), None, None);
                                return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
                            },
                        DomainEventPayload::RuntimeRequestUpdated(request) => approvals::respond(io, request)?,
                        _ => {},
                    }
                }
                continue;
            }
            ev = io.rx.recv() => ev,
        };
        let next = next
            .map(|event| redact_managed_event(event, io.managed_mcp.as_ref()))
            .transpose()?;
        match next {
            Some(AcpIoEvent::Envelope(env)) => match env {
                JsonRpcEnvelope::Response(resp) if resp.id == expected_id => {
                    if let Some(err) = resp.error {
                        return Err(ServerRuntimeError::Process(format!(
                            "ACP JSON-RPC error {}: {}",
                            err.code, err.message
                        )));
                    }
                    let val = resp.result.unwrap_or(Value::Null);
                    return serde_json::from_value::<T>(val)
                        .map_err(|e| ServerRuntimeError::Process(e.to_string()));
                }
                JsonRpcEnvelope::Response(_) => {}
                JsonRpcEnvelope::Request(req) => {
                    if !approvals::handle(io, &req)? {
                        handle_agent_request_for_driver(
                            io.writer,
                            &req,
                            io.input.runtime_mode,
                            io.input.interaction_mode,
                            Some(io.ctx.driver.as_str()),
                        )?;
                    }
                }
                JsonRpcEnvelope::Notification(notif) => {
                    if !accept_updates {
                        continue;
                    }
                    if let Some(update) =
                        decode_session_update(&notif.method, notif.params.as_ref())
                    {
                        let now_iso = crate::outbox_state::utc_now_iso();
                        let events = io.ctx.translate_update(&update.update, &now_iso)?;
                        if !events.is_empty() {
                            commit_runtime_events(
                                io.sink,
                                &io.input.run.thread_id,
                                "runtime.acp.stream",
                                &now_iso,
                                events,
                                Vec::new(),
                            )?;
                        }
                    }
                }
            },
            Some(AcpIoEvent::Eof) | None => {
                return Err(ServerRuntimeError::Process(
                    "ACP subprocess closed stdout before responding".to_owned(),
                ));
            }
            Some(AcpIoEvent::Error(msg)) => {
                return Err(ServerRuntimeError::Process(msg));
            }
        }
    }
}

fn redact_managed_event(
    event: AcpIoEvent,
    lease: Option<&ManagedSpecMcpLease>,
) -> Result<AcpIoEvent, ServerRuntimeError> {
    let Some(lease) = lease else {
        return Ok(event);
    };
    match event {
        AcpIoEvent::Envelope(envelope) => {
            let value = envelope.to_value().map_err(|_| {
                ServerRuntimeError::Process("Could not redact ACP envelope".to_owned())
            })?;
            let encoded = serde_json::to_string(&value)?;
            let output = lease.redact(&encoded);
            let value = serde_json::from_str(&output)?;
            JsonRpcEnvelope::from_value(value)
                .map(AcpIoEvent::Envelope)
                .map_err(|_| {
                    ServerRuntimeError::Process("Could not decode redacted ACP envelope".to_owned())
                })
        }
        AcpIoEvent::Error(message) => Ok(AcpIoEvent::Error(lease.redact(&message))),
        AcpIoEvent::Eof => Ok(AcpIoEvent::Eof),
    }
}

fn initialize_request() -> InitializeRequest {
    InitializeRequest {
        protocol_version: ACP_PROTOCOL_VERSION,
        client_capabilities: ClientCapabilities {
            fs: FileSystemCapabilities {
                read_text_file: false,
                write_text_file: false,
            },
            terminal: false,
        },
        client_info: Some(ImplementationInfo {
            name: "legion-server-runtime".to_owned(),
            title: Some("LegionCode Server Runtime".to_owned()),
            version: crate::SERVER_RUNTIME_VERSION.to_owned(),
        }),
        meta: None,
    }
}
