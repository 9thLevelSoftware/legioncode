use std::collections::BTreeMap;

use legion_contracts::ids::RuntimeRequestId;
use legion_contracts::orchestration::{ProviderApprovalDecision, RuntimeRequest};
use legion_contracts::policy::RuntimeMode;
use legion_providers::acp::codec::{JsonRpcId, JsonRpcRequest};
use legion_providers::acp::permissions::{RequestPermissionRequest, select_permission_option};
use legion_providers::acp::presentation::ToolCallKind;
use legion_providers::acp::protocol::METHOD_SESSION_REQUEST_PERMISSION;
use serde_json::{Value, json};

use super::AcpLoopIo;
use crate::approvals::{ApprovalPrompt, PendingApproval};
use crate::error::ServerRuntimeError;

pub(super) struct Pending {
    approval: PendingApproval,
    rpc_id: JsonRpcId,
    native: RequestPermissionRequest,
}

pub(super) type PendingApprovals = BTreeMap<RuntimeRequestId, Pending>;

pub(super) fn handle(
    io: &mut AcpLoopIo<'_>,
    request: &JsonRpcRequest,
) -> Result<bool, ServerRuntimeError> {
    if request.method != METHOD_SESSION_REQUEST_PERMISSION {
        return Ok(false);
    }
    let native: RequestPermissionRequest =
        serde_json::from_value(request.params.clone().unwrap_or(Value::Null))?;
    let file_change = matches!(
        native.tool_call.kind,
        Some(ToolCallKind::Edit | ToolCallKind::Delete | ToolCallKind::Move)
    );
    let mutating = file_change || matches!(native.tool_call.kind, Some(ToolCallKind::Execute));
    let managed_tool = io.ctx.driver.as_str() == "antigravity"
        && legion_providers::drivers::antigravity::is_antigravity_legion_mcp_request(
            native.tool_call.title.as_deref(),
            native.tool_call.raw_input.as_ref(),
        );
    let mode = if managed_tool {
        RuntimeMode::FullAccess
    } else {
        io.input.runtime_mode
    };
    let automatic = crate::approvals::automatic_decision(
        mode,
        io.input.interaction_mode,
        file_change,
        mutating,
    );
    if let Some(decision) = automatic {
        let response = select_permission_option(
            &native,
            Some(decision),
            Some(mode),
            Some(io.input.interaction_mode),
        );
        io.writer
            .send_response_ok(request.id.clone(), serde_json::to_value(response)?)?;
        return Ok(true);
    }
    let kind = if file_change {
        "file-change"
    } else if matches!(native.tool_call.kind, Some(ToolCallKind::Execute)) {
        "command"
    } else {
        "permission"
    };
    let title = native
        .tool_call
        .title
        .clone()
        .unwrap_or_else(|| "Provider permission request".to_owned());
    let options = native
        .options
        .iter()
        .map(|option| {
            use legion_providers::acp::permissions::PermissionOptionKind;
            let decision = match option.kind {
                PermissionOptionKind::AllowOnce => "accept",
                PermissionOptionKind::AllowAlways => "acceptForSession",
                PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways => "decline",
                PermissionOptionKind::Unknown(_) => "cancel",
            };
            json!({"decision":decision,"label":option.name})
        })
        .collect();
    let native_id = serde_json::to_string(&request.id)?;
    if let Some(approval) = crate::approvals::begin(
        io.sink,
        io.ctx,
        ApprovalPrompt {
            native_id: &native_id,
            kind,
            title,
            options: Some(options),
        },
    )? {
        io.pending_approvals.insert(
            approval.request.id.clone(),
            Pending {
                approval,
                rpc_id: request.id.clone(),
                native,
            },
        );
    } else {
        let response = select_permission_option(
            &native,
            Some(ProviderApprovalDecision::Cancel),
            Some(mode),
            Some(io.input.interaction_mode),
        );
        io.writer
            .send_response_ok(request.id.clone(), serde_json::to_value(response)?)?;
    }
    Ok(true)
}

pub(super) fn respond(
    io: &mut AcpLoopIo<'_>,
    response: &RuntimeRequest,
) -> Result<(), ServerRuntimeError> {
    if response.status != "resolved" {
        return Ok(());
    }
    let Some(pending) = io.pending_approvals.remove(&response.id) else {
        return Ok(());
    };
    let answer = select_permission_option(
        &pending.native,
        response.decision,
        Some(io.input.runtime_mode),
        Some(io.input.interaction_mode),
    );
    let result = io
        .writer
        .send_response_ok(pending.rpc_id, serde_json::to_value(answer)?);
    crate::approvals::finish(io.sink, io.ctx, pending.approval, Some(response))?;
    result
}

pub(super) fn cancel(io: &mut AcpLoopIo<'_>) -> Result<(), ServerRuntimeError> {
    for pending in std::mem::take(&mut io.pending_approvals).into_values() {
        crate::approvals::finish(io.sink, io.ctx, pending.approval, None)?;
    }
    Ok(())
}
