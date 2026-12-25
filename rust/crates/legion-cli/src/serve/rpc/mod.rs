//! Modular Safe Rust WebSocket RPC dispatchers covering every unary method in
//! `WS_METHODS` and `ORCHESTRATION_V2_WS_METHODS` (`@legioncode/contracts`).

mod agent_sessions;
mod architecture;
mod assets_attachments;
mod assets_paths;
mod chat_sender;
mod fs_browse;
pub(crate) mod git_actions;
pub(crate) mod git_stacked_action;
mod mcp_apps;
mod orchestration;
mod orchestration_commands;
mod orchestration_diff;
mod orchestration_launch;
mod orchestration_queries;
mod orchestration_search;
pub(crate) mod peer_links_rpc;
mod peers_secrets_share;
pub(crate) mod preview_device_peers;
mod projects_create;
mod projects_files;
mod projects_fs;
mod projects_search;
mod providers_acp;
mod providers_usage;
mod scm_hosts_clone;
mod scm_issues;
mod scm_prs;
mod scm_prs_actions;
mod scm_prs_issues;
pub(crate) mod server_config;
mod server_ops;
pub(crate) mod server_settings;
mod server_telemetry;
mod server_updates;
pub(crate) mod tasks_sessions_mcp;
mod tasks_webhooks_mcp;
pub(super) mod tile_assistant;
mod vcs_git;
mod vcs_review;
pub(crate) mod workbench;
mod workflow_board;
mod workflow_board_cli_adoption;
mod workflow_board_cli_component_assurance;
mod workflow_board_cli_confirm;
mod workflow_board_cli_decisions;
mod workflow_board_cli_method_completion;
mod workflow_board_local_delivery;
mod workflow_board_m3;
mod workflow_board_m4;
mod workflow_board_title_reconciliation;
mod workflow_board_verification_output;
pub(crate) mod workflows_feedback;
mod workspace_folders_rpc;
mod workspace_walk;

#[cfg(test)]
mod tests_architecture;
#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_extra;
#[cfg(test)]
mod tests_orch;
#[cfg(test)]
mod tests_scm_ops;

use std::sync::Arc;
use std::time::SystemTime;

use legion_contracts::permissions::RpcCallerKind;
use legion_persistence::ownership::format_iso8601_utc;
use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::AppState;
pub(super) use chat_sender::with_chat_sender;
pub(super) use workflow_board::dispatch_advance_integration_ref;
pub(super) use workflow_board::dispatch_authenticated_board_action;
pub(super) use workflow_board::dispatch_execution_objective_command;
pub(super) use workflow_board::dispatch_reconcile_integration_ref;
pub(super) use workflow_board::dispatch_workflow_approval;
pub(super) use workflow_board::{
    dispatch_manual_acceptance, dispatch_retry_step, dispatch_start_stage,
};
pub(super) use workflow_board_local_delivery::dispatch_local_delivery;
pub(super) use workflow_board_title_reconciliation::dispatch_title_reconciliation;
pub(super) use workflow_board_verification_output::dispatch_verification_output;
mod workflow_board_authority;
pub(super) use workflow_board::{dispatch_release_command, dispatch_release_native_check};
pub(super) use workflow_board_authority::{
    dispatch_review_remediation, dispatch_stage_draft_authorization,
};
pub(super) use workflow_board_cli_adoption::dispatch_assessed_cli_adoption;
pub(super) use workflow_board_cli_component_assurance::{
    dispatch_component_assurance, dispatch_component_assurance_set,
};
pub(super) use workflow_board_cli_confirm::dispatch_cli_mapping_confirmation;
pub(super) use workflow_board_cli_decisions::{
    dispatch_cli_comparison_selection, dispatch_cli_decision_adoption,
};
pub(super) use workflow_board_cli_method_completion::dispatch_cli_method_completion;

/// Dispatches a single unary WebSocket RPC call against live `legioncode serve` state as an interactive client.
#[cfg(test)]
pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    dispatch_with_caller(state, RpcCallerKind::Client, tag, payload).await
}

/// Dispatches a single unary WebSocket RPC call with explicit [`RpcCallerKind`] enforcement.
pub(crate) async fn dispatch_with_caller(
    state: &Arc<AppState>,
    caller_kind: RpcCallerKind,
    tag: &str,
    payload: Value,
) -> RpcExit {
    if let Some(method) = tag
        .strip_prefix("orchestration.v2.")
        .or_else(|| tag.strip_prefix("orchestration."))
    {
        return orchestration::dispatch(state, method, payload).await;
    }

    match tag {
        "providers.listDrivers"
        | "checkpoints.getDiff"
        | "diagnostics.traceSummary"
        | "themes.read" => super::rpc_wave_d::dispatch(state, tag, payload),
        "resources.sample" | "surfaces.decorateDiff" | "surfaces.mobileChrome" => {
            super::rpc_wave_h::dispatch(tag, payload)
        }
        "terminal.open" | "terminal.write" | "terminal.resize" | "terminal.clear"
        | "terminal.close" | "terminal.snapshot" => {
            super::rpc_terminal::dispatch(&state.terminal_runtime, tag, payload)
        }
        _ if tag.starts_with("projects.")
            || tag.starts_with("filesystem.")
            || tag == "shell.openInEditor" =>
        {
            projects_fs::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("assets.") || tag.starts_with("attachments.") => {
            assets_attachments::dispatch(state, tag, payload)
        }
        "server.probe" | "server.getConfig" => server_config::dispatch(state, tag, payload).await,
        "server.getSettings"
        | "server.updateSettings"
        | "server.upsertKeybinding"
        | "server.removeKeybinding" => server_settings::dispatch(state, tag, payload),
        "server.refreshProviders"
        | "server.updateProvider"
        | "server.getUsageSummary"
        | "server.refreshUsageRates" => providers_usage::dispatch(state, tag, payload).await,
        _ if tag.starts_with("server.") && tag.contains("AcpRegistry") => {
            providers_acp::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("provider.") || tag.starts_with("cloud.") => {
            providers_usage::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("server.") => server_ops::dispatch(state, tag, payload).await,
        _ if tag.starts_with("vcs.")
            || tag.starts_with("worktreeSetup.")
            || tag.starts_with("git.")
            || tag.starts_with("review.") =>
        {
            vcs_git::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("pullRequests.")
            || tag.starts_with("issues.")
            || tag.starts_with("issueTrackers.")
            || tag.starts_with("sourceControl.")
            || tag.starts_with("projectClone.") =>
        {
            scm_prs_issues::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("scheduledTasks.")
            || tag.starts_with("agentSessions.")
            || tag.starts_with("mcpApps.") =>
        {
            tasks_sessions_mcp::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("workspace.") => workspace_folders_rpc::dispatch(state, tag, payload),
        _ if tag.starts_with("workflows.") || tag == "agentFeedback.answerRequest" => {
            workflows_feedback::dispatch(state, tag, payload).await
        }
        "workflowBoard.tilePropose" | "workflowBoard.tileValidate" | "workflowBoard.tileCancel" => {
            tile_assistant::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("workflowBoard.") => {
            workflow_board::dispatch(state, tag, payload).await
        }
        _ if tag.starts_with("architecture.") => architecture::dispatch(state, tag, payload).await,
        _ if tag.starts_with("workbench.") => {
            workbench::dispatch(state, caller_kind, tag, payload).await
        }
        "peerLinks.names"
        | "peerLinks.threadHistoryPage"
        | "peerLinks.threadItem"
        | "peerLinks.pairClient"
        | "peerLinks.pairLink" => peer_links_rpc::dispatch(state, tag, payload).await,
        _ if tag.starts_with("preview.")
            || tag.starts_with("device.")
            || tag.starts_with("peerLinks.")
            || tag == "secrets.answerRequest"
            || tag == "guestShare.create" =>
        {
            preview_device_peers::dispatch(state, tag, payload).await
        }
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    }
}

pub(crate) fn rpc_fail(tag: &str, message: &str) -> RpcExit {
    RpcExit::Failure {
        cause: vec![RpcCauseReason::Fail {
            error: json!({
                "_tag": tag,
                "message": message,
            }),
        }],
    }
}

pub(crate) fn rpc_fail_obj(error: Value) -> RpcExit {
    RpcExit::Failure {
        cause: vec![RpcCauseReason::Fail { error }],
    }
}

pub(crate) fn parse_payload<T: DeserializeOwned>(payload: Value) -> Result<T, RpcExit> {
    serde_json::from_value(payload).map_err(|err| rpc_fail("ParseError", &err.to_string()))
}

pub(crate) fn parse_optional_payload<T: Default + DeserializeOwned>(
    payload: Value,
) -> Result<T, RpcExit> {
    if payload.is_null() {
        Ok(T::default())
    } else {
        parse_payload(payload)
    }
}

pub(crate) fn with_db<F, T>(state: &AppState, op: F) -> Result<T, RpcExit>
where
    F: FnOnce(&Connection) -> Result<T, RpcExit>,
{
    let guard = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| rpc_fail("SqliteError", "database mutex poisoned"))?;
    op(&guard)
}

pub(crate) fn with_db_mut<F, T>(state: &AppState, op: F) -> Result<T, RpcExit>
where
    F: FnOnce(&mut Connection) -> Result<T, RpcExit>,
{
    let mut guard = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| rpc_fail("SqliteError", "database mutex poisoned"))?;
    op(&mut guard)
}

pub(crate) fn utc_now_iso() -> String {
    format_iso8601_utc(SystemTime::now())
}

pub(crate) fn base64url_encode(input: &[u8]) -> String {
    let std_b64 = super::rpc_wave_h::encode_standard_base64(input);
    std_b64
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

pub(crate) fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut k_pad = [0_u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_pad[..32].copy_from_slice(&hashed);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36_u8; BLOCK_SIZE];
    let mut opad = [0x5c_u8; BLOCK_SIZE];
    for idx in 0..BLOCK_SIZE {
        ipad[idx] ^= k_pad[idx];
        opad[idx] ^= k_pad[idx];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let outer_digest = outer.finalize();
    let mut out = [0_u8; 32];
    out.copy_from_slice(&outer_digest);
    out
}
