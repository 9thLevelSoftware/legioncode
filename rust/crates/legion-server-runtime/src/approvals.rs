use legion_contracts::ids::{CommandId, RuntimeRequestId, TurnItemId};
use legion_contracts::orchestration::{
    DomainEventPayload, NativeRefStrength, ProviderApprovalDecision, ProviderRef, RunStatus,
    RuntimeRequest, TurnItem, TurnItemKind, TurnItemStatus,
};
use legion_orchestrator::sink::event_codec::PersistedEvent;
use legion_orchestrator::sink::{CommitCommandInput, EventSink, EventSubscriber};
use serde_json::{Value, json};

use crate::error::ServerRuntimeError;
use crate::turn_events::TurnEmitContext;
use crate::turn_events_builders::TurnItemMeta;

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;

pub(crate) struct ApprovalPrompt<'a> {
    pub native_id: &'a str,
    pub kind: &'a str,
    pub title: String,
    pub options: Option<Vec<Value>>,
}

pub(crate) struct PendingApproval {
    pub request: RuntimeRequest,
    item: TurnItem,
}

pub(crate) fn begin(
    sink: &EventSink,
    ctx: &mut TurnEmitContext,
    prompt: ApprovalPrompt<'_>,
) -> Result<Option<PendingApproval>, ServerRuntimeError> {
    crate::stream_coalescer::flush(sink, ctx)?;
    let now = crate::outbox_state::utc_now_iso();
    let id = RuntimeRequestId::new(format!("approval-{}", uuid::Uuid::new_v4()))
        .map_err(|error| ServerRuntimeError::Persistence(error.to_string()))?;
    let request = RuntimeRequest {
        id: id.clone(),
        node_id: ctx.root_node_id.clone(),
        provider_turn_id: Some(ctx.provider_turn_id.clone()),
        native_request_ref: Some(ProviderRef {
            driver: ctx.driver.clone(),
            native_id: Some(prompt.native_id.to_owned()),
            strength: NativeRefStrength::Strong,
            fingerprint: None,
            ordinal: None,
        }),
        kind: prompt.kind.to_owned(),
        status: "pending".to_owned(),
        response_capability: json!({"type":"live","providerSessionId":ctx.provider_session_id,"supportsFeedback":false}),
        created_at: now.clone(),
        resolved_at: None,
        decision: None,
        feedback: None,
        answers: None,
    };
    let ordinal = ctx.alloc_ordinal();
    let item = ctx.make_turn_item(
        TurnItemMeta {
            id: TurnItemId::new(format!("item-{id}"))
                .map_err(|error| ServerRuntimeError::Persistence(error.to_string()))?,
            ordinal,
            status: TurnItemStatus::Waiting,
            completed_at: None,
            title: Some(&prompt.title),
            now_iso: &now,
        },
        TurnItemKind::ApprovalRequest {
            request_id: id,
            request_kind: prompt.kind.to_owned(),
            prompt: Some(prompt.title.clone()),
            reason: None,
            full_access_override: None,
            app_name: None,
            options: prompt.options,
        },
    );
    let pending = PendingApproval { request, item };
    if commit(sink, ctx, &pending, true)? {
        Ok(Some(pending))
    } else {
        Ok(None)
    }
}

pub(crate) fn finish(
    sink: &EventSink,
    ctx: &TurnEmitContext,
    mut pending: PendingApproval,
    response: Option<&RuntimeRequest>,
) -> Result<(), ServerRuntimeError> {
    let now = crate::outbox_state::utc_now_iso();
    if let Some(response) = response {
        pending.request = response.clone();
        pending.item.base.status = TurnItemStatus::Completed;
    } else {
        "cancelled".clone_into(&mut pending.request.status);
        pending.request.decision = Some(ProviderApprovalDecision::Cancel);
        pending.request.resolved_at = Some(now.clone());
        pending.item.base.status = TurnItemStatus::Cancelled;
    }
    pending.item.base.updated_at.clone_from(&now);
    pending.item.base.completed_at = Some(now);
    commit(sink, ctx, &pending, false)?;
    Ok(())
}

fn commit(
    sink: &EventSink,
    ctx: &TurnEmitContext,
    pending: &PendingApproval,
    opening: bool,
) -> Result<bool, ServerRuntimeError> {
    let now = crate::outbox_state::utc_now_iso();
    let mut input = CommitCommandInput {
        command_id: CommandId::new(format!("cmd-approval-{}", uuid::Uuid::new_v4()))
            .map_err(|error| ServerRuntimeError::Persistence(error.to_string()))?,
        command_type: "runtime.approval".to_owned(),
        thread_id: ctx.thread_id.clone(),
        actor_kind: "provider".to_owned(),
        causation_event_id: None,
        correlation_id: None,
        now_iso: now.clone(),
        outbox_effects: Vec::new(),
        events: vec![
            ctx.wrap_event(
                &now,
                DomainEventPayload::RuntimeRequestUpdated(pending.request.clone()),
            )?,
            ctx.wrap_event(
                &now,
                DomainEventPayload::TurnItemUpdated(Box::new(pending.item.clone())),
            )?,
        ],
    };
    Ok(sink.with_tx(|tx| {
        let current = legion_orchestrator::sink::projection_apply::load_run_projection(tx.conn()?, &ctx.run_id)?;
        let active = current.as_ref().is_some_and(|run| matches!(run.status, RunStatus::Running | RunStatus::Starting | RunStatus::Waiting));
        if opening && !active { return Ok(false); }
        if opening && let Some(mut run) = current {
            run.status = RunStatus::Waiting;
            input.events.push(ctx.wrap_event(&now, DomainEventPayload::RunUpdated { event_type: "run.updated".to_owned(), run: Box::new(run) }).map_err(|error| legion_orchestrator::sink::SinkError::Codec(error.to_string()))?);
        }
        tx.commit_command(&input)?;
        if !opening && active {
            let awaiting: i64 = tx.conn()?.query_row("SELECT COUNT(*) FROM orchestration_v2_projection_runtime_requests WHERE thread_id = ?1 AND provider_turn_id = ?2 AND status = 'pending'", [ctx.thread_id.as_str(), ctx.provider_turn_id.as_str()], |row| row.get(0))?;
            if awaiting == 0 && let Some(mut run) = legion_orchestrator::sink::projection_apply::load_run_projection(tx.conn()?, &ctx.run_id)? {
                run.status = RunStatus::Running;
                input.command_id = CommandId::new(format!("cmd-approval-resume-{}", uuid::Uuid::new_v4())).map_err(|error| legion_orchestrator::sink::SinkError::Codec(error.to_string()))?;
                input.events = vec![ctx.wrap_event(&now, DomainEventPayload::RunUpdated { event_type: "run.updated".to_owned(), run: Box::new(run) }).map_err(|error| legion_orchestrator::sink::SinkError::Codec(error.to_string()))?];
                tx.commit_command(&input)?;
            }
        }
        Ok(true)
    })?)
}

pub(crate) async fn next_event(subscriber: &mut Option<EventSubscriber>) -> Option<PersistedEvent> {
    let Some(receiver) = subscriber.as_mut() else {
        return std::future::pending().await;
    };
    let event = receiver.recv().await;
    if event.is_none() {
        *subscriber = None;
    }
    event
}

pub(crate) fn automatic_decision(
    mode: legion_contracts::policy::RuntimeMode,
    interaction: legion_contracts::orchestration::ProviderInteractionMode,
    file_change: bool,
    mutating: bool,
) -> Option<ProviderApprovalDecision> {
    use legion_contracts::orchestration::ProviderInteractionMode;
    use legion_contracts::policy::RuntimeMode;

    if interaction == ProviderInteractionMode::Plan && mutating {
        Some(ProviderApprovalDecision::Decline)
    } else if mode == RuntimeMode::FullAccess
        || (mode == RuntimeMode::AutoAcceptEdits && file_change)
    {
        Some(ProviderApprovalDecision::Accept)
    } else {
        None
    }
}
