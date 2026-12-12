//! Process-local turn setup, streaming and retirement.

use super::idle::check_silent_exit_failure;
use super::{NonAcpProcessRegistry, NonAcpSubprocessInput, register_and_start_non_acp_turn};
use crate::error::ServerRuntimeError;
use crate::non_acp_subprocess_loop::{
    SubprocessLoopCtx, drive_non_acp_lines, finalize_non_acp_turn, spawn_supervised_non_acp,
};
use crate::non_acp_subprocess_proto::{NonAcpSubprocessKind, write_initial_prompt};
use crate::non_acp_turn_sink::NonAcpStreamSummary;
use legion_contracts::ids::RunId;
use legion_contracts::orchestration::RunStatus;
use legion_orchestrator::sink::EventSink;
use legion_providers::drivers::ProviderLaunchSpec;
use legion_providers::non_acp::codex_app_server::CodexAppServerCodec;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex, atomic::Ordering};

pub(crate) async fn execute_scoped_non_acp_turn(
    sink: &EventSink,
    registry: &NonAcpProcessRegistry,
    launch: &ProviderLaunchSpec,
    input: &NonAcpSubprocessInput,
    managed_mcp: Option<&crate::managed_spec_mcp::ManagedSpecMcpLease>,
) -> Result<(), ServerRuntimeError> {
    let mut sub = Some(sink.pubsub().subscribe());
    if run_is_stopped(sink, &input.run.id)? {
        return Ok(());
    }
    let cwd = launch
        .cwd
        .as_deref()
        .map_or_else(|| input.workspace_root.clone(), PathBuf::from);
    let mut launch = launch.clone();
    if input.kind == NonAcpSubprocessKind::ClaudeStreamJson
        && let Some(id) = &input.prompt.resume_id
    {
        launch.args.extend(["--resume".to_owned(), id.clone()]);
    }
    let spawned = spawn_supervised_non_acp(&launch, &cwd)?;
    let driver_slug = match input.kind {
        NonAcpSubprocessKind::CodexAppServer => "codex",
        NonAcpSubprocessKind::ClaudeStreamJson => "claudeAgent",
        NonAcpSubprocessKind::CursorSidecar => "cursor",
        NonAcpSubprocessKind::PiCli => "pi",
    };
    let mut started = register_and_start_non_acp_turn(
        sink,
        registry,
        input,
        driver_slug,
        spawned.token,
        &spawned.supervisor,
        &spawned.writer,
    )?;
    let mut rx = spawned.rx;

    let mut codex_codec = CodexAppServerCodec::new();
    let (codex_ts_req, _) = write_initial_prompt(
        input.kind,
        &spawned.writer,
        &mut codex_codec,
        &input.prompt,
        &cwd.to_string_lossy(),
        &input.run.model_selection.model,
        input.runtime_mode,
    )?;

    let mut summary = NonAcpStreamSummary {
        run_ordinal: input.run.ordinal.max(1),
        ..NonAcpStreamSummary::default()
    };
    let mut loop_ctx = SubprocessLoopCtx {
        managed_mcp,
        rx: &mut rx,
        sub: &mut sub,
        writer: &spawned.writer,
        codex_codec: &mut codex_codec,
        codex_ts_req,
        input,
        sink,
        ctx: &mut started.ctx,
        summary: &mut summary,
        native_thread_id: &started.native_thread_id,
        interrupted: &started.interrupted,
        interrupt_notify: &started.interrupt_notify,
    };
    let mut stream_res = drive_non_acp_lines(&mut loop_ctx).await;

    registry.remove(&input.run.id);
    rx.close();
    spawned.writer.close();
    let was_interrupted = started.interrupted.load(Ordering::SeqCst);
    let mut early_exit_status: Option<std::process::ExitStatus> = None;
    if let Ok(mut sup_guard) = spawned.supervisor.lock() {
        if stream_res.is_ok()
            && !summary.terminal_seen
            && !was_interrupted
            && let Ok(Some(st)) =
                sup_guard.wait_timeout(spawned.token, std::time::Duration::from_millis(500))
        {
            early_exit_status = Some(st);
        }
        let _ = sup_guard.terminate_child(spawned.token);
        let _ = sup_guard.terminate_tree(1);
    }
    if stream_res.is_ok() && !summary.terminal_seen && !was_interrupted {
        stream_res = check_silent_exit_failure(
            driver_slug,
            early_exit_status,
            redacted_stderr(spawned.stderr_capture.as_ref(), managed_mcp).as_ref(),
            &started.ctx,
        );
    }

    stream_res = settle_output_capture(&mut rx, stream_res).await;

    finalize_non_acp_turn(
        sink,
        input,
        &mut started.ctx,
        &summary,
        stream_res,
        redacted_stderr(spawned.stderr_capture.as_ref(), managed_mcp).as_ref(),
        was_interrupted,
    )
}
async fn settle_output_capture(
    receiver: &mut crate::non_acp_subprocess_proto::LineReceiver,
    result: Result<(), ServerRuntimeError>,
) -> Result<(), ServerRuntimeError> {
    let captured = receiver.finish().await.map_err(ServerRuntimeError::Process);
    result.and(captured)
}

fn redacted_stderr(
    raw: Option<&Arc<StdMutex<String>>>,
    lease: Option<&crate::managed_spec_mcp::ManagedSpecMcpLease>,
) -> Option<Arc<StdMutex<String>>> {
    let raw = raw?;
    match lease {
        None => Some(Arc::clone(raw)),
        Some(lease) => {
            let captured = raw.lock().ok()?;
            Some(Arc::new(StdMutex::new(lease.redact(&captured))))
        }
    }
}

fn run_is_stopped(sink: &EventSink, run_id: &RunId) -> Result<bool, ServerRuntimeError> {
    let conn = sink
        .db()
        .lock()
        .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
    Ok(
        legion_orchestrator::sink::projection_apply::load_run_projection(&conn, run_id)?
            .is_some_and(|run| matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled)),
    )
}
