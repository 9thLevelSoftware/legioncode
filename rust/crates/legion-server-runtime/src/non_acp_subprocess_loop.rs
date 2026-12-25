//! Async streaming read loop & finalization for non-ACP subprocess turns.

mod approvals;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use legion_contracts::ids::CommandId;
use legion_contracts::orchestration::{DomainEventPayload, RunStatus};
use legion_orchestrator::outbox::{OutboxEffectRequest, PendingOutboxEffect};
use legion_orchestrator::sink::{EventSink, EventSubscriber};
use legion_process_ffi::env::SanitizedChildEnv;
use legion_process_ffi::pipes::PipeSetConfig;
use legion_process_ffi::supervisor::{JobProcessSupervisor, ProcessToken, SpawnSpec};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_providers::non_acp::NonAcpTurnUpdate;
use legion_providers::non_acp::codex_app_server::CodexAppServerCodec;
use serde_json::Value;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::acp_protocol_io::{
    format_error_with_stderr, format_process_failure, spawn_stderr_collector,
};
use crate::error::ServerRuntimeError;
use crate::non_acp_subprocess::NonAcpSubprocessInput;
use crate::non_acp_subprocess_proto::{
    ChildLineWriter, LineIoEvent, LineReceiver, NonAcpSubprocessKind, parse_line_for_kind,
    send_codex_turn_start, spawn_line_reader,
};
use crate::non_acp_turn_sink::{NonAcpStreamSummary, apply_non_acp_update};
use crate::turn_events::{TurnEmitContext, commit_runtime_events};

pub(crate) struct SpawnedNonAcpChild {
    pub supervisor: Arc<StdMutex<JobProcessSupervisor>>,
    pub token: ProcessToken,
    pub writer: ChildLineWriter,
    pub rx: LineReceiver,
    pub stderr_capture: Option<Arc<StdMutex<String>>>,
}

pub(crate) fn spawn_supervised_non_acp(
    launch: &ProviderLaunchSpec,
    cwd: &Path,
) -> Result<SpawnedNonAcpChild, ServerRuntimeError> {
    let mut env = SanitizedChildEnv::from_os_env();
    for removed in &launch.removed_env_keys {
        let _ = env.remove(removed);
    }
    for (k, v) in &launch.env {
        env.set(k.as_str(), v.as_str());
    }
    let (program, args) =
        crate::driver_resolver::resolve_spawn_program_args(&launch.executable, &launch.args);
    let spawn_spec = SpawnSpec::new(program)
        .args(args)
        .cwd(cwd)
        .env(env)
        .stdio(PipeSetConfig::piped())
        .windows_no_window(true);

    let mut sup =
        JobProcessSupervisor::new().map_err(|e| ServerRuntimeError::Process(e.to_string()))?;
    sup.set_kill_on_drop(true);
    let (token, mut pipes) = sup
        .spawn(&spawn_spec)
        .map_err(|e| ServerRuntimeError::Process(e.to_string()))?;
    let supervisor = Arc::new(StdMutex::new(sup));
    let writer = ChildLineWriter::new(pipes.take_stdin());
    let stdout = pipes
        .take_stdout()
        .ok_or_else(|| ServerRuntimeError::Process("child stdout pipe missing".to_owned()))?;
    let rx = spawn_line_reader(stdout);
    let stderr_capture = pipes.take_stderr().map(spawn_stderr_collector);
    Ok(SpawnedNonAcpChild {
        supervisor,
        token,
        writer,
        rx,
        stderr_capture,
    })
}

pub(crate) struct SubprocessLoopCtx<'a> {
    pub managed_mcp: Option<&'a crate::managed_spec_mcp::ManagedSpecMcpLease>,
    pub rx: &'a mut LineReceiver,
    pub sub: &'a mut Option<EventSubscriber>,
    pub writer: &'a ChildLineWriter,
    pub codex_codec: &'a mut CodexAppServerCodec,
    pub codex_ts_req: Option<u64>,
    pub input: &'a NonAcpSubprocessInput,
    pub sink: &'a EventSink,
    pub ctx: &'a mut TurnEmitContext,
    pub summary: &'a mut NonAcpStreamSummary,
    pub native_thread_id: &'a Arc<StdMutex<Option<String>>>,
    pub interrupted: &'a Arc<AtomicBool>,
    pub interrupt_notify: &'a Arc<Notify>,
}

pub(crate) async fn drive_non_acp_lines(
    loop_ctx: &mut SubprocessLoopCtx<'_>,
) -> Result<(), ServerRuntimeError> {
    let mut pending = approvals::PendingApprovals::new();
    let result = drive_lines(loop_ctx, &mut pending).await;
    let cleanup = approvals::cancel(loop_ctx, pending);
    result.and(cleanup)
}

async fn drive_lines(
    loop_ctx: &mut SubprocessLoopCtx<'_>,
    pending: &mut approvals::PendingApprovals,
) -> Result<(), ServerRuntimeError> {
    let mut codex_turn_sent = loop_ctx.input.kind != NonAcpSubprocessKind::CodexAppServer;
    loop {
        if loop_ctx.interrupted.load(Ordering::SeqCst) {
            return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
        }
        let deadline = loop_ctx.ctx.stream_deadline();
        let next = tokio::select! {
            () = crate::stream_coalescer::wait(deadline) => {
                crate::stream_coalescer::flush(loop_ctx.sink, loop_ctx.ctx)?;
                continue;
            }
            () = loop_ctx.interrupt_notify.notified() => {
                return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
            }
            event = crate::approvals::next_event(loop_ctx.sub) => {
                if let Some(event) = event {
                    match &event.event.payload {
                        DomainEventPayload::RunUpdated { run, .. }
                            if run.id == loop_ctx.input.run.id && matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled) => {
                                loop_ctx.interrupted.store(true, Ordering::SeqCst);
                                return Err(ServerRuntimeError::Process("turn interrupted".to_owned()));
                            },
                        DomainEventPayload::RuntimeRequestUpdated(request) => approvals::respond(loop_ctx, pending, request)?,
                        _ => {},
                    }
                }
                continue;
            }
            item = loop_ctx.rx.recv() => item,
        };
        match next {
            Some(LineIoEvent::Line(line)) => {
                let line = match loop_ctx.managed_mcp {
                    Some(lease) => lease.redact(&line),
                    None => line,
                };
                if process_non_acp_line(loop_ctx, &line, &mut codex_turn_sent, pending)? {
                    return Ok(());
                }
            }
            Some(LineIoEvent::Eof) | None => {
                if loop_ctx.input.kind == NonAcpSubprocessKind::CodexAppServer
                    && !loop_ctx.summary.terminal_seen
                {
                    loop_ctx
                        .summary
                        .codex_retirement
                        .mark_terminated("codex app-server closed stdout");
                }
                return Ok(());
            }
            Some(LineIoEvent::Error(msg)) => {
                if loop_ctx.input.kind == NonAcpSubprocessKind::CodexAppServer {
                    loop_ctx.summary.codex_retirement.mark_terminated(&msg);
                }
                return Err(ServerRuntimeError::Process(msg));
            }
        }
    }
}

fn process_non_acp_line(
    loop_ctx: &mut SubprocessLoopCtx<'_>,
    line: &str,
    codex_turn_sent: &mut bool,
    pending: &mut approvals::PendingApprovals,
) -> Result<bool, ServerRuntimeError> {
    let now_iso = crate::outbox_state::utc_now_iso();
    if line.trim().is_empty() {
        return Ok(false);
    }
    if loop_ctx.input.kind == NonAcpSubprocessKind::CodexAppServer {
        loop_ctx
            .summary
            .codex_retirement
            .reject_if_retired()
            .map_err(|e| ServerRuntimeError::Process(e.display_message()))?;
    }
    if loop_ctx.input.kind == NonAcpSubprocessKind::ClaudeStreamJson {
        loop_ctx
            .summary
            .handle_claude_thinking_line(line, loop_ctx.ctx.assistant_message_id.as_str());
    }
    maybe_send_codex_turn_start(loop_ctx, line, codex_turn_sent)?;
    let updates = parse_line_for_kind(loop_ctx.input.kind, loop_ctx.codex_codec, line)?;
    if updates.is_empty() {
        return Ok(false);
    }
    let frame_kind = claude_frame_kind(loop_ctx.input.kind, line);
    let suppress_asst_text =
        frame_kind == Some("assistant") && loop_ctx.summary.saw_stream_text_delta;
    let suppress_asst_thinking =
        frame_kind == Some("assistant") && loop_ctx.summary.saw_stream_thinking_delta;
    if frame_kind == Some("assistant") {
        loop_ctx.summary.saw_stream_text_delta = false;
        loop_ctx.summary.saw_stream_thinking_delta = false;
    }
    let mut batch = Vec::new();
    for upd in updates {
        if frame_kind == Some("stream_event") {
            if matches!(&upd, NonAcpTurnUpdate::AssistantTextDelta { text } if !text.is_empty()) {
                loop_ctx.summary.saw_stream_text_delta = true;
            }
            if matches!(&upd, NonAcpTurnUpdate::ReasoningDelta { text } if !text.is_empty()) {
                loop_ctx.summary.saw_stream_thinking_delta = true;
            }
        }
        if suppress_asst_text && matches!(&upd, NonAcpTurnUpdate::AssistantTextDelta { .. }) {
            continue;
        }
        if suppress_asst_thinking && matches!(&upd, NonAcpTurnUpdate::ReasoningDelta { .. }) {
            continue;
        }
        if let NonAcpTurnUpdate::PermissionRequested {
            ref request_id,
            ref tool_name,
            ref detail,
        } = upd
        {
            approvals::request(loop_ctx, pending, request_id, tool_name, detail)?;
        }
        if let NonAcpTurnUpdate::SessionStarted {
            ref provider_session_id,
            ..
        } = upd
            && let Ok(mut g) = loop_ctx.native_thread_id.lock()
            && g.is_none()
        {
            *g = Some(provider_session_id.clone());
        }
        batch.extend(apply_non_acp_update(
            loop_ctx.ctx,
            loop_ctx.summary,
            upd,
            &now_iso,
            &loop_ctx.input.run.model_selection.model,
        )?);
    }
    if !batch.is_empty() {
        commit_runtime_events(
            loop_ctx.sink,
            &loop_ctx.input.run.thread_id,
            "runtime.non-acp.stream",
            &now_iso,
            batch,
            Vec::new(),
        )?;
    }
    Ok(loop_ctx.summary.terminal_seen)
}

fn maybe_send_codex_turn_start(
    loop_ctx: &mut SubprocessLoopCtx<'_>,
    line: &str,
    codex_turn_sent: &mut bool,
) -> Result<(), ServerRuntimeError> {
    if !*codex_turn_sent
        && let Some(ts_id) = loop_ctx.codex_ts_req
        && let Some(thread_id_str) = extract_codex_thread_id(line, ts_id)
    {
        if let Ok(mut guard) = loop_ctx.native_thread_id.lock() {
            *guard = Some(thread_id_str.clone());
        }
        loop_ctx.ctx.native_session_id = Some(thread_id_str.clone());
        let _ = send_codex_turn_start(
            loop_ctx.writer,
            loop_ctx.codex_codec,
            &thread_id_str,
            &loop_ctx.input.prompt,
        )?;
        *codex_turn_sent = true;
    }
    Ok(())
}

pub(crate) fn claude_frame_kind(kind: NonAcpSubprocessKind, line: &str) -> Option<&'static str> {
    if kind != NonAcpSubprocessKind::ClaudeStreamJson {
        return None;
    }
    let val: Value = serde_json::from_str(line).ok()?;
    match val.get("type").and_then(Value::as_str) {
        Some("stream_event") => Some("stream_event"),
        Some("assistant") => Some("assistant"),
        _ => None,
    }
}

pub(crate) fn finalize_non_acp_turn(
    sink: &EventSink,
    input: &NonAcpSubprocessInput,
    ctx: &mut TurnEmitContext,
    summary: &NonAcpStreamSummary,
    stream_res: Result<(), ServerRuntimeError>,
    stderr_capture: Option<&Arc<StdMutex<String>>>,
    was_interrupted: bool,
) -> Result<(), ServerRuntimeError> {
    let (final_status, failure_note) = if was_interrupted {
        (RunStatus::Interrupted, None)
    } else if stream_res.is_ok() && summary.failure_message.is_none() {
        (RunStatus::Completed, None)
    } else {
        let base = stream_res
            .as_ref()
            .err()
            .map(ToString::to_string)
            .or_else(|| summary.failure_message.clone())
            .unwrap_or_else(|| "provider turn failed".to_owned());
        (
            RunStatus::Failed,
            Some(format_error_with_stderr(&base, stderr_capture)),
        )
    };
    let finished_at = crate::outbox_state::utc_now_iso();
    let finish_events = ctx.build_finish_events_with_error(
        &input.run,
        input.attempt.as_ref(),
        final_status,
        failure_note.as_deref(),
        &finished_at,
    )?;
    let mut followups = Vec::new();
    if final_status == RunStatus::Completed {
        let cmd_id = CommandId::new(format!("cmd-followup-{}", Uuid::new_v4()))
            .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?;
        followups.push(PendingOutboxEffect {
            id: format!("eff-cp-{}", Uuid::new_v4()),
            command_id: cmd_id.clone(),
            thread_id: input.run.thread_id.clone(),
            request: OutboxEffectRequest::CheckpointCapture {
                run_id: input.run.id.clone(),
                scope_id: input.scope_id.clone(),
            },
            available_at: None,
        });
        if input.queue_title_generate {
            followups.push(PendingOutboxEffect {
                id: format!("eff-title-{}", Uuid::new_v4()),
                command_id: cmd_id,
                thread_id: input.run.thread_id.clone(),
                request: OutboxEffectRequest::ThreadTitleGenerate {
                    kind: "initial".to_owned(),
                    message_id: Some(input.run.user_message_id.clone()),
                },
                available_at: None,
            });
        }
    }
    commit_runtime_events(
        sink,
        &input.run.thread_id,
        "runtime.non-acp.turn-finished",
        &finished_at,
        finish_events,
        followups,
    )?;

    if was_interrupted {
        return Ok(());
    }
    if let Err(err) = stream_res {
        return Err(format_process_failure(err, stderr_capture));
    }
    if let Some(ref msg) = summary.failure_message {
        return Err(ServerRuntimeError::Process(msg.clone()));
    }
    Ok(())
}

fn extract_codex_thread_id(line: &str, expected_rpc_id: u64) -> Option<String> {
    let val: Value = serde_json::from_str(line).ok()?;
    let id_matches = val
        .get("id")
        .and_then(Value::as_u64)
        .is_some_and(|n| n == expected_rpc_id);
    if !id_matches {
        return None;
    }
    val.get("result")
        .and_then(|r| {
            r.get("thread")
                .and_then(|t| t.get("id"))
                .or_else(|| r.get("threadId"))
        })
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| Some("codex-thread-1".to_owned()))
}
