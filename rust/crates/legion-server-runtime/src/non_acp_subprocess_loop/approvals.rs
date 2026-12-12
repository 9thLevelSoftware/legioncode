use std::collections::BTreeMap;

use legion_contracts::ids::RuntimeRequestId;
use legion_contracts::orchestration::{ProviderApprovalDecision, RuntimeRequest};
use serde_json::Value;

use super::SubprocessLoopCtx;
use crate::approvals::{ApprovalPrompt, PendingApproval};
use crate::error::ServerRuntimeError;
use crate::non_acp_subprocess_proto::send_permission_reply;

pub(super) struct Pending {
    approval: PendingApproval,
    native_id: String,
    tool: String,
    detail: Value,
}

pub(super) type PendingApprovals = BTreeMap<RuntimeRequestId, Pending>;

pub(super) fn request(
    ctx: &mut SubprocessLoopCtx<'_>,
    pending: &mut PendingApprovals,
    native_id: &str,
    tool: &str,
    detail: &Value,
) -> Result<(), ServerRuntimeError> {
    let name = tool.to_ascii_lowercase();
    let file_change = name.contains("patch")
        || name.contains("filechange")
        || matches!(
            name.as_str(),
            "write" | "edit" | "multiedit" | "notebookedit"
        );
    let read_only = matches!(
        name.as_str(),
        "read" | "glob" | "grep" | "ls" | "webfetch" | "websearch"
    );
    if let Some(decision) = crate::approvals::automatic_decision(
        ctx.input.runtime_mode,
        ctx.input.interaction_mode,
        file_change,
        !read_only,
    ) {
        return send_permission_reply(
            ctx.input.kind,
            ctx.writer,
            native_id,
            tool,
            detail,
            decision,
        );
    }
    let kind = if file_change {
        "file-change"
    } else if name.contains("command") || name == "bash" {
        "command"
    } else {
        "permission"
    };
    let prompt = detail
        .get("command")
        .or_else(|| detail.get("input"))
        .map_or_else(|| tool.to_owned(), |input| format!("{tool}\n{input}"));
    let approval = crate::approvals::begin(
        ctx.sink,
        ctx.ctx,
        ApprovalPrompt {
            native_id,
            kind,
            title: prompt,
            options: None,
        },
    )?;
    if let Some(approval) = approval {
        pending.insert(
            approval.request.id.clone(),
            Pending {
                approval,
                native_id: native_id.to_owned(),
                tool: tool.to_owned(),
                detail: detail.clone(),
            },
        );
        Ok(())
    } else {
        send_permission_reply(
            ctx.input.kind,
            ctx.writer,
            native_id,
            tool,
            detail,
            ProviderApprovalDecision::Cancel,
        )
    }
}

pub(super) fn respond(
    ctx: &SubprocessLoopCtx<'_>,
    pending: &mut PendingApprovals,
    response: &RuntimeRequest,
) -> Result<(), ServerRuntimeError> {
    if response.status != "resolved" {
        return Ok(());
    }
    let Some(request) = pending.remove(&response.id) else {
        return Ok(());
    };
    let result = send_permission_reply(
        ctx.input.kind,
        ctx.writer,
        &request.native_id,
        &request.tool,
        &request.detail,
        response
            .decision
            .unwrap_or(ProviderApprovalDecision::Cancel),
    );
    crate::approvals::finish(ctx.sink, ctx.ctx, request.approval, Some(response))?;
    result
}

pub(super) fn cancel(
    ctx: &SubprocessLoopCtx<'_>,
    pending: PendingApprovals,
) -> Result<(), ServerRuntimeError> {
    for request in pending.into_values() {
        crate::approvals::finish(ctx.sink, ctx.ctx, request.approval, None)?;
    }
    Ok(())
}
