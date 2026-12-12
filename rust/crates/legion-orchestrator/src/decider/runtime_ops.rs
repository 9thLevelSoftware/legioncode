use legion_contracts::orchestration::{
    DomainEvent, DomainEventPayload, RuntimeRequestRespondCommand,
};

use crate::decider::thread_ops::require_live_thread;
use crate::decider::types::{CommandDecision, DeciderError, derived_event_id};
use crate::sink::projection_apply::DeciderThreadState;

pub(super) fn decide_runtime_request_response(
    state: &DeciderThreadState,
    command: &RuntimeRequestRespondCommand,
    now_iso: &str,
) -> Result<CommandDecision, DeciderError> {
    let thread = require_live_thread(state, &command.thread_id)?;
    let request = state
        .runtime_requests
        .get(&command.request_id)
        .ok_or_else(|| {
            DeciderError::InvalidRequest(
                "Approval request does not belong to this thread.".to_owned(),
            )
        })?;
    if request.status != "pending"
        || request
            .response_capability
            .get("type")
            .and_then(serde_json::Value::as_str)
            != Some("live")
    {
        return Err(DeciderError::Conflict(
            "Approval request is no longer awaiting a live response.".to_owned(),
        ));
    }
    if command.decision.is_none() {
        return Err(DeciderError::InvalidRequest(
            "An approval decision is required.".to_owned(),
        ));
    }
    let mut resolved = request.clone();
    "resolved".clone_into(&mut resolved.status);
    resolved.resolved_at = Some(now_iso.to_owned());
    resolved.decision = command.decision;
    resolved.feedback.clone_from(&command.feedback);
    resolved.answers.clone_from(&command.answers);
    let event = DomainEvent {
        id: derived_event_id(&command.command_id, 0)?,
        thread_id: command.thread_id.clone(),
        run_id: None,
        node_id: Some(request.node_id.clone()),
        driver: None,
        provider_instance_id: Some(thread.provider_instance_id.clone()),
        raw_event_id: None,
        occurred_at: now_iso.to_owned(),
        payload: DomainEventPayload::RuntimeRequestUpdated(resolved),
    };
    Ok(CommandDecision {
        command_id: command.command_id.clone(),
        command_type: "runtime-request.respond".to_owned(),
        thread_id: command.thread_id.clone(),
        events: vec![event],
        outbox_effects: Vec::new(),
        rollback_intent: None,
        resulting_thread: Some(thread),
    })
}
