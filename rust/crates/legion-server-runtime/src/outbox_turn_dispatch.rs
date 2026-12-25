//! Driver-specific `ProviderTurnStart` dispatch helper split from `outbox_executor`.

use std::path::PathBuf;

use legion_contracts::ids::{CheckpointScopeId, ProviderThreadId, RunId};
use legion_contracts::orchestration::{Run, RunAttempt};
use legion_contracts::policy::RuntimeMode;
use legion_orchestrator::Orchestrator;
use legion_providers::drivers::ProviderLaunchSpec;

use crate::acp_registry::{AcpDriverSpec, AcpProcessRegistry};
use crate::acp_subprocess::{AcpTurnInput, execute_acp_turn_with_mcp};
use crate::error::ServerRuntimeError;
use crate::non_acp_http::{NonAcpHttpDriver, NonAcpHttpTurnInput, execute_non_acp_http_turn};
use crate::non_acp_subprocess::{
    NonAcpProcessRegistry, NonAcpSubprocessInput, execute_non_acp_subprocess_turn,
};
use crate::non_acp_subprocess_proto::NonAcpSubprocessKind;
use crate::outbox_state::LoadedThreadContext;
use crate::replay_driver::{ReplayTurnInput, execute_dev_replay_turn};

#[path = "provider_input.rs"]
mod provider_input;
pub use provider_input::ProviderInput;

/// Provider backend configured for a registered `provider_instance_id`.
#[derive(Debug, Clone)]
pub enum ProviderDriverMode {
    /// Deterministic local `Replay (dev)` driver.
    DevReplay,
    /// External ACP stdio subprocess CLI binary.
    AcpCli(AcpDriverSpec),
    /// `OpenAI` Codex App Server NDJSON-RPC subprocess.
    CodexAppServer(ProviderLaunchSpec),
    /// Anthropic Claude CLI `--output-format stream-json` subprocess.
    ClaudeStreamJson(ProviderLaunchSpec),
    /// Cursor agent sidecar JSON-lines subprocess.
    CursorSidecar(ProviderLaunchSpec),
    /// Pi coding agent CLI subprocess.
    PiCli(ProviderLaunchSpec),
    /// `OpenCode` HTTP session + SSE event stream.
    OpenCodeHttp {
        /// Base URL of the `OpenCode` HTTP server.
        base_url: String,
        /// Optional pre-encoded `Authorization` header.
        auth_header: Option<String>,
        /// Optional model override.
        model: Option<String>,
    },
    /// Grok / xAI OpenAI-compatible SSE streaming endpoint.
    GrokHttp {
        /// Optional endpoint override (`""` uses xAI default).
        endpoint_url: String,
        /// Bearer API key.
        api_key: String,
        /// Optional model override.
        model: Option<String>,
    },
}

impl ProviderDriverMode {
    /// Whether one turn can be given the board's planning tools with a credential of its own.
    pub(crate) const fn takes_managed_tools(&self) -> bool {
        matches!(self, Self::CodexAppServer(_) | Self::ClaudeStreamJson(_))
    }
}

pub(crate) struct TurnDispatchRequest<'a> {
    pub(crate) driver_mode: ProviderDriverMode,
    pub(crate) ctx: LoadedThreadContext,
    pub(crate) workspace_root: PathBuf,
    pub(crate) run_id: &'a RunId,
    pub(crate) now_iso: &'a str,
}

struct TurnSharedMeta {
    run: Run,
    attempt: Option<RunAttempt>,
    runtime_mode: RuntimeMode,
    interaction_mode: legion_contracts::orchestration::ProviderInteractionMode,
    workspace_root: PathBuf,
    prompt: ProviderInput,
    provider_thread_id: Option<ProviderThreadId>,
    now_iso: String,
    scope_id: CheckpointScopeId,
    next_item_ordinal: u64,
    queue_title_generate: bool,
}

pub(crate) async fn dispatch_turn_start(
    orchestrator: &Orchestrator,
    acp_registry: &AcpProcessRegistry,
    non_acp_registry: &NonAcpProcessRegistry,
    managed_spec_mcp: Option<&crate::ManagedSpecMcp>,
    req: TurnDispatchRequest<'_>,
) -> Result<(), ServerRuntimeError> {
    let (driver_mode, meta) = prepare_turn(orchestrator, req)?;
    match driver_mode {
        ProviderDriverMode::DevReplay => {
            let input = ReplayTurnInput {
                run: meta.run,
                attempt: meta.attempt,
                workspace_root: meta.workspace_root.to_string_lossy().into_owned(),
                prompt: meta.prompt.text,
                provider_thread_id: meta.provider_thread_id,
                scenario: None,
                now_iso: meta.now_iso,
                scope_id: meta.scope_id,
                next_item_ordinal: meta.next_item_ordinal,
                queue_title_generate: meta.queue_title_generate,
            };
            execute_dev_replay_turn(orchestrator.sink(), &input)
        }
        ProviderDriverMode::AcpCli(spec) => {
            let input = AcpTurnInput {
                run: meta.run,
                attempt: meta.attempt,
                runtime_mode: meta.runtime_mode,
                interaction_mode: meta.interaction_mode,
                workspace_root: meta.workspace_root,
                prompt: meta.prompt,
                provider_thread_id: meta.provider_thread_id,
                now_iso: meta.now_iso,
                scope_id: meta.scope_id,
                next_item_ordinal: meta.next_item_ordinal,
                queue_title_generate: meta.queue_title_generate,
            };
            execute_acp_turn_with_mcp(
                orchestrator.sink(),
                acp_registry,
                &spec,
                &input,
                managed_spec_mcp,
            )
            .await
        }
        ProviderDriverMode::OpenCodeHttp {
            base_url,
            auth_header,
            model,
        } => {
            let drv = NonAcpHttpDriver::OpenCode {
                base_url,
                auth_header,
                model,
            };
            execute_http_mode(orchestrator, &drv, meta).await
        }
        ProviderDriverMode::GrokHttp {
            endpoint_url,
            api_key,
            model,
        } => {
            let drv = NonAcpHttpDriver::Grok {
                endpoint_url,
                api_key,
                model,
            };
            execute_http_mode(orchestrator, &drv, meta).await
        }
        other => {
            execute_subprocess_mode(
                orchestrator,
                non_acp_registry,
                other,
                meta,
                managed_spec_mcp,
            )
            .await
        }
    }
}

async fn execute_http_mode(
    orchestrator: &Orchestrator,
    driver: &NonAcpHttpDriver,
    meta: TurnSharedMeta,
) -> Result<(), ServerRuntimeError> {
    let input = NonAcpHttpTurnInput {
        run: meta.run,
        attempt: meta.attempt,
        runtime_mode: meta.runtime_mode,
        interaction_mode: meta.interaction_mode,
        prompt: meta.prompt,
        provider_thread_id: meta.provider_thread_id,
        now_iso: meta.now_iso,
        scope_id: meta.scope_id,
        next_item_ordinal: meta.next_item_ordinal,
        queue_title_generate: meta.queue_title_generate,
    };
    execute_non_acp_http_turn(orchestrator.sink(), driver, &input).await
}

async fn execute_subprocess_mode(
    orchestrator: &Orchestrator,
    non_acp_registry: &NonAcpProcessRegistry,
    mode: ProviderDriverMode,
    meta: TurnSharedMeta,
    managed_spec_mcp: Option<&crate::ManagedSpecMcp>,
) -> Result<(), ServerRuntimeError> {
    let managed = mode.takes_managed_tools();
    let (kind, launch) = match mode {
        ProviderDriverMode::CodexAppServer(launch) => {
            (NonAcpSubprocessKind::CodexAppServer, launch)
        }
        ProviderDriverMode::ClaudeStreamJson(launch) => {
            (NonAcpSubprocessKind::ClaudeStreamJson, launch)
        }
        ProviderDriverMode::CursorSidecar(launch) => (NonAcpSubprocessKind::CursorSidecar, launch),
        ProviderDriverMode::PiCli(launch) => (NonAcpSubprocessKind::PiCli, launch),
        _ => {
            return Err(ServerRuntimeError::Process(
                "unexpected driver mode in subprocess dispatch".to_owned(),
            ));
        }
    };
    let input = NonAcpSubprocessInput {
        kind,
        interaction_mode: meta.interaction_mode,
        run: meta.run,
        attempt: meta.attempt,
        runtime_mode: meta.runtime_mode,
        workspace_root: meta.workspace_root,
        prompt: meta.prompt,
        provider_thread_id: meta.provider_thread_id,
        now_iso: meta.now_iso,
        scope_id: meta.scope_id,
        next_item_ordinal: meta.next_item_ordinal,
        queue_title_generate: meta.queue_title_generate,
    };
    if managed {
        crate::non_acp_managed_spec::execute(
            orchestrator,
            non_acp_registry,
            &launch,
            &input,
            managed_spec_mcp,
        )
        .await
    } else {
        execute_non_acp_subprocess_turn(orchestrator.sink(), non_acp_registry, &launch, &input)
            .await
    }
}

fn prepare_turn(
    orchestrator: &Orchestrator,
    req: TurnDispatchRequest<'_>,
) -> Result<(ProviderDriverMode, TurnSharedMeta), ServerRuntimeError> {
    let run = req.ctx.find_run(req.run_id)?.clone();
    crate::workflow_board::record_objective_process_owner(orchestrator, &req.driver_mode, &run)?;
    let attempt = req.ctx.find_attempt(&run);
    let prompt = ProviderInput::load(orchestrator, &req.ctx, &run, &req.driver_mode)?;
    let side_run = run.fresh_context == Some(true)
        && req
            .ctx
            .messages_by_id
            .get(run.user_message_id.as_str())
            .is_some_and(|m| m.scheduled_task_id.is_some());
    let provider_thread_id = if side_run {
        Some(
            ProviderThreadId::new(format!("scheduled-{}", run.id))
                .map_err(|e| ServerRuntimeError::Process(e.to_string()))?,
        )
    } else {
        req.ctx.thread.active_provider_thread_id
    };
    let scope_id = CheckpointScopeId::new(crate::git_checkpoints::thread_scope(&req.ctx.thread.id))
        .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?;
    let queue_title = req.ctx.thread.title_renamed != Some(true) && run.ordinal <= 1;
    let meta = TurnSharedMeta {
        run,
        attempt,
        runtime_mode: req.ctx.thread.runtime_mode,
        interaction_mode: req.ctx.thread.interaction_mode,
        workspace_root: req.workspace_root,
        prompt,
        provider_thread_id,
        now_iso: req.now_iso.to_owned(),
        scope_id,
        next_item_ordinal: req.ctx.next_item_ordinal,
        queue_title_generate: queue_title,
    };

    Ok((req.driver_mode, meta))
}
