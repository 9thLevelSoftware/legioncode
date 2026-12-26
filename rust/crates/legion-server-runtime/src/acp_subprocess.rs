//! Live external ACP subprocess turn runner over stdio NDJSON.

mod approvals;
mod protocol;
use protocol::drive_acp_protocol;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use legion_contracts::ids::{
    CheckpointScopeId, ProviderDriverKind, ProviderSessionId, ProviderThreadId,
};
use legion_contracts::orchestration::{ProviderInteractionMode, Run, RunAttempt, RunStatus};
use legion_contracts::policy::RuntimeMode;
use legion_orchestrator::sink::{EventSink, EventSubscriber};
use legion_process_ffi::env::SanitizedChildEnv;
use legion_process_ffi::pipes::PipeSetConfig;
use legion_process_ffi::supervisor::{JobProcessSupervisor, SpawnSpec};
use tokio::sync::{Notify, mpsc};

use crate::acp_protocol_io::{
    AcpIoEvent, AcpWriter, finalize_acp_turn, spawn_stderr_collector, spawn_stdout_reader,
};
use crate::acp_registry::{AcpDriverSpec, AcpProcessRegistry, ActiveTurnEntry};
use crate::error::ServerRuntimeError;
use crate::managed_spec_mcp::{ManagedSpecMcp, ManagedSpecMcpLease};
use crate::turn_events::{TurnEmitContext, commit_runtime_events};

/// Inputs for running one live ACP stdio subprocess turn.
#[derive(Debug, Clone)]
pub struct AcpTurnInput {
    /// Target run record.
    pub run: Run,
    /// Target run attempt record if present.
    pub attempt: Option<RunAttempt>,
    /// Thread runtime permission mode.
    pub runtime_mode: RuntimeMode,
    /// Thread interaction mode.
    pub interaction_mode: ProviderInteractionMode,
    /// Project/worktree working directory.
    pub workspace_root: PathBuf,
    /// User prompt text.
    pub prompt: crate::outbox_turn_dispatch::ProviderInput,
    /// Existing provider thread ID if already bound.
    pub provider_thread_id: Option<ProviderThreadId>,
    /// ISO-8601 base timestamp.
    pub now_iso: String,
    /// Checkpoint scope identifier queued upon normal completion.
    pub scope_id: CheckpointScopeId,
    /// Next timeline item ordinal.
    pub next_item_ordinal: u64,
    /// Whether to enqueue `ThreadTitleGenerate` upon completion.
    pub queue_title_generate: bool,
}

struct AcpLoopIo<'a> {
    sink: &'a EventSink,
    registry: &'a AcpProcessRegistry,
    input: &'a AcpTurnInput,
    managed_mcp: Option<ManagedSpecMcpLease>,
    session_model: Option<&'a str>,
    session_model_timeout: Duration,
    pending_approvals: approvals::PendingApprovals,
    writer: &'a AcpWriter,
    rx: &'a mut mpsc::UnboundedReceiver<AcpIoEvent>,
    sub: &'a mut Option<EventSubscriber>,
    ctx: &'a mut TurnEmitContext,
    acp_session_id: &'a Arc<StdMutex<Option<String>>>,
    interrupted: &'a Arc<AtomicBool>,
    interrupt_notify: &'a Arc<Notify>,
}

struct SpawnedAcpChild {
    supervisor: Arc<StdMutex<JobProcessSupervisor>>,
    token: legion_process_ffi::supervisor::ProcessToken,
    writer: AcpWriter,
    rx: mpsc::UnboundedReceiver<AcpIoEvent>,
    stderr_capture: Option<Arc<StdMutex<String>>>,
}

fn spawn_acp_child(
    spec: &AcpDriverSpec,
    workspace_root: &std::path::Path,
) -> Result<SpawnedAcpChild, ServerRuntimeError> {
    let mut env = SanitizedChildEnv::from_os_env();
    for (k, v) in &spec.env_overrides {
        env.set(k.as_str(), v.as_str());
    }
    let raw_program = spec.program.to_string_lossy();
    let raw_args: Vec<String> = spec
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let (program, args) =
        crate::driver_resolver::resolve_spawn_program_args(&raw_program, &raw_args);
    let spawn_spec = SpawnSpec::new(program)
        .args(args)
        .cwd(workspace_root)
        .env(env)
        .stdio(PipeSetConfig::piped())
        .windows_no_window(spec.windows_no_window);

    let mut sup =
        JobProcessSupervisor::new().map_err(|e| ServerRuntimeError::Process(e.to_string()))?;
    sup.set_kill_on_drop(true);
    let (token, mut pipes) = sup
        .spawn(&spawn_spec)
        .map_err(|e| ServerRuntimeError::Process(e.to_string()))?;
    let supervisor = Arc::new(StdMutex::new(sup));
    let writer = AcpWriter::new(pipes.take_stdin());
    let stdout = pipes
        .take_stdout()
        .ok_or_else(|| ServerRuntimeError::Process("child stdout pipe missing".to_owned()))?;
    let rx = spawn_stdout_reader(stdout);
    let stderr_capture = pipes.take_stderr().map(spawn_stderr_collector);
    Ok(SpawnedAcpChild {
        supervisor,
        token,
        writer,
        rx,
        stderr_capture,
    })
}

/// Spawn and drive one bidirectional ACP stdio subprocess turn to completion or interruption.
pub async fn execute_acp_turn(
    sink: &EventSink,
    registry: &AcpProcessRegistry,
    spec: &AcpDriverSpec,
    input: &AcpTurnInput,
) -> Result<(), ServerRuntimeError> {
    execute_acp_turn_with_mcp(sink, registry, spec, input, None).await
}

pub(crate) async fn execute_acp_turn_with_mcp(
    sink: &EventSink,
    registry: &AcpProcessRegistry,
    spec: &AcpDriverSpec,
    input: &AcpTurnInput,
    managed_mcp: Option<&ManagedSpecMcp>,
) -> Result<(), ServerRuntimeError> {
    let mut sub = Some(sink.pubsub().subscribe());
    {
        let conn = sink
            .db()
            .lock()
            .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
        if legion_orchestrator::sink::projection_apply::load_run_projection(&conn, &input.run.id)?
            .is_some_and(|run| matches!(run.status, RunStatus::Interrupted | RunStatus::Cancelled))
        {
            return Ok(());
        }
    }
    let mut spawned = spawn_acp_child(spec, &input.workspace_root)?;
    let driver_slug = spec.driver_slug.as_deref().unwrap_or_else(|| {
        legion_providers::drivers::normalize_driver_slug(input.run.provider_instance_id.as_str())
    });
    let driver = ProviderDriverKind::new(driver_slug)
        .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?;
    let session_id = ProviderSessionId::new(format!("psess-{}", input.run.id.as_str()))
        .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?;
    let p_thread_id = match input.provider_thread_id.clone() {
        Some(existing) => existing,
        None => ProviderThreadId::new(format!("pthread-{}", input.run.thread_id.as_str()))
            .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?,
    };
    let acp_session_id = Arc::new(StdMutex::new(None));
    let interrupted = Arc::new(AtomicBool::new(false));
    let interrupt_notify = Arc::new(Notify::new());

    registry.insert(ActiveTurnEntry {
        run_id: input.run.id.clone(),
        thread_id: input.run.thread_id.clone(),
        provider_session_id: session_id.clone(),
        provider_thread_id: p_thread_id.clone(),
        token: spawned.token,
        supervisor: Arc::clone(&spawned.supervisor),
        writer: spawned.writer.clone(),
        acp_session_id: Arc::clone(&acp_session_id),
        interrupted: Arc::clone(&interrupted),
        interrupt_notify: Arc::clone(&interrupt_notify),
    });

    let mut ctx = TurnEmitContext::new(
        &input.run,
        driver,
        session_id,
        p_thread_id,
        input.now_iso.clone(),
        input.next_item_ordinal,
    )?;
    ctx.native_session_id.clone_from(&input.prompt.resume_id);
    let start_events =
        ctx.build_start_events(&input.run, input.attempt.as_ref(), &input.now_iso)?;
    commit_runtime_events(
        sink,
        &input.run.thread_id,
        "runtime.acp.turn-started",
        &input.now_iso,
        start_events,
        Vec::new(),
    )?;

    let mut io = AcpLoopIo {
        sink,
        registry,
        input,
        managed_mcp: None,
        session_model: spec.session_model.as_deref(),
        session_model_timeout: spec.session_model_timeout,
        pending_approvals: approvals::PendingApprovals::new(),
        writer: &spawned.writer,
        rx: &mut spawned.rx,
        sub: &mut sub,
        ctx: &mut ctx,
        acp_session_id: &acp_session_id,
        interrupted: &interrupted,
        interrupt_notify: &interrupt_notify,
    };
    let result = drive_acp_protocol(&mut io, managed_mcp).await;
    let cleanup = approvals::cancel(&mut io);
    let result = result.and_then(|stop| cleanup.map(|()| stop));
    let result = if driver_slug == "antigravity" {
        result.map_err(crate::antigravity_account::explain_turn_error)
    } else {
        result
    };
    let lease = io.managed_mcp.take();

    registry.remove(&input.run.id);
    spawned.writer.close_stdin();
    if let Ok(mut sup_guard) = spawned.supervisor.lock() {
        let _ = sup_guard.terminate_child(spawned.token);
        let _ = sup_guard.terminate_tree(1);
    }

    let stderr = lease
        .as_ref()
        .map_or(spawned.stderr_capture.clone(), |lease| {
            let raw = spawned.stderr_capture.as_ref()?.lock().ok()?;
            Some(Arc::new(StdMutex::new(lease.redact(&raw))))
        });
    finalize_acp_turn(sink, input, &mut ctx, result, &interrupted, stderr.as_ref())
}
