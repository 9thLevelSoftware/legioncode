use std::collections::BTreeMap;

use legion_contracts::ids::RuntimeRequestId;
use legion_contracts::orchestration::{ProviderApprovalDecision, RuntimeRequest};
use legion_providers::non_acp::opencode_sse::build_opencode_permission_reply_request;
use serde_json::Value;

use super::{HttpStreamState, send_spec};
use crate::approvals::{ApprovalPrompt, PendingApproval};
use crate::error::ServerRuntimeError;

pub(super) struct OpenCodePermissions {
    pub base_url: String,
    pub auth_header: Option<String>,
    pub session_id: String,
}

pub(super) struct Pending {
    approval: PendingApproval,
    native_id: String,
}

pub(super) type PendingApprovals = BTreeMap<RuntimeRequestId, Pending>;

pub(super) async fn request(
    state: &mut HttpStreamState<'_>,
    native_id: &str,
    tool: &str,
    detail: &Value,
) -> Result<(), ServerRuntimeError> {
    if state.opencode_permissions.is_none() {
        return Err(ServerRuntimeError::Upstream(
            "The HTTP provider cannot answer tool approval requests".to_owned(),
        ));
    }
    let name = tool.to_ascii_lowercase();
    let file_change = matches!(name.as_str(), "edit" | "write" | "patch");
    let read_only = matches!(name.as_str(), "read" | "glob" | "grep" | "list");
    if let Some(decision) = crate::approvals::automatic_decision(
        state.input.runtime_mode,
        state.input.interaction_mode,
        file_change,
        !read_only,
    ) {
        let permissions = state.opencode_permissions.as_ref().ok_or_else(|| {
            ServerRuntimeError::Upstream("OpenCode permission session is unavailable".to_owned())
        })?;
        let spec = build_opencode_permission_reply_request(
            &permissions.base_url,
            None,
            &permissions.session_id,
            native_id,
            decision,
        );
        send_spec(state.client, spec, permissions.auth_header.as_deref()).await?;
        return Ok(());
    }
    let request = crate::approvals::begin(
        state.sink,
        state.ctx,
        ApprovalPrompt {
            native_id,
            kind: if file_change {
                "file-change"
            } else {
                "permission"
            },
            title: format!("{tool}\n{detail}"),
            options: None,
        },
    )?;
    if let Some(approval) = request {
        state.pending_approvals.insert(
            approval.request.id.clone(),
            Pending {
                approval,
                native_id: native_id.to_owned(),
            },
        );
    }
    Ok(())
}

pub(super) async fn respond(
    state: &mut HttpStreamState<'_>,
    response: &RuntimeRequest,
) -> Result<(), ServerRuntimeError> {
    if response.status != "resolved" {
        return Ok(());
    }
    let Some(request) = state.pending_approvals.remove(&response.id) else {
        return Ok(());
    };
    let permissions = state.opencode_permissions.as_ref().ok_or_else(|| {
        ServerRuntimeError::Upstream("OpenCode permission session is unavailable".to_owned())
    })?;
    let spec = build_opencode_permission_reply_request(
        &permissions.base_url,
        None,
        &permissions.session_id,
        &request.native_id,
        response
            .decision
            .unwrap_or(ProviderApprovalDecision::Cancel),
    );
    let result = send_spec(state.client, spec, permissions.auth_header.as_deref()).await;
    crate::approvals::finish(state.sink, state.ctx, request.approval, Some(response))?;
    result.map(|_| ())
}

pub(super) fn cancel(state: &mut HttpStreamState<'_>) -> Result<(), ServerRuntimeError> {
    for request in std::mem::take(&mut state.pending_approvals).into_values() {
        crate::approvals::finish(state.sink, state.ctx, request.approval, None)?;
    }
    Ok(())
}
