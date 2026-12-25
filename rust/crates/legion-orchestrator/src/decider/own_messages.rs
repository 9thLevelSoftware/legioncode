//! Timeline rows for the messages a person or agent sends into a thread.

use std::collections::HashMap;

use legion_contracts::ids::{RunId, TurnItemId};
use legion_contracts::orchestration::{
    ConversationMessage, DomainEvent, DomainEventPayload, Run, RunStatus, TurnItem, TurnItemBase,
    TurnItemKind, TurnItemStatus,
};

use crate::decider::types::{CommandDecision, DeciderError, derived_event_id};
use crate::sink::projection_apply::DeciderThreadState;

/// Adds a timeline row for every message this decision hands to a turn.
///
/// A queued message gets its row when its turn starts, so it lands after the work it waited for.
pub(super) fn with_message_items(
    state: &DeciderThreadState,
    mut decision: CommandDecision,
    now_iso: &str,
) -> Result<CommandDecision, DeciderError> {
    let mut runs: HashMap<RunId, Run> = state
        .runs
        .iter()
        .map(|run| (run.id.clone(), run.clone()))
        .collect();
    let mut last_ordinal = state.last_item_ordinal;
    let mut items = Vec::new();
    for event in &decision.events {
        let sent = match &event.payload {
            DomainEventPayload::RunUpdated { run, .. } => {
                let previous = runs.insert(run.id.clone(), (**run).clone());
                let popped = run.status == RunStatus::Running
                    && previous.is_some_and(|previous| previous.status == RunStatus::Queued);
                popped
                    .then(|| state.messages_by_id.get(&run.user_message_id))
                    .flatten()
                    .map(|message| (message, (**run).clone(), "queued_turn"))
            }
            DomainEventPayload::MessageUpdated(message) if message.role == "user" => message
                .run_id
                .as_ref()
                .and_then(|id| runs.get(id))
                .filter(|run| run.status != RunStatus::Queued)
                .map(|run| {
                    let starts = run.user_message_id == message.id;
                    (
                        &**message,
                        run.clone(),
                        if starts { "turn_start" } else { "steer" },
                    )
                }),
            _ => None,
        };
        let Some((message, run, intent)) = sent.filter(|(m, ..)| m.notification.is_none()) else {
            continue;
        };
        // The running turn numbers its next row itself, so a steer shares the last row's ordinal
        // and sorts after it by id.
        if intent != "steer" {
            last_ordinal += 1;
        }
        items.push(build_item(message, &run, intent, last_ordinal, now_iso)?);
    }
    for item in items {
        decision.events.push(DomainEvent {
            id: derived_event_id(&decision.command_id, decision.events.len())?,
            thread_id: decision.thread_id.clone(),
            run_id: item.base.run_id.clone(),
            node_id: None,
            driver: None,
            provider_instance_id: None,
            raw_event_id: None,
            occurred_at: now_iso.to_owned(),
            payload: DomainEventPayload::TurnItemUpdated(Box::new(item)),
        });
    }
    Ok(decision)
}

fn build_item(
    message: &ConversationMessage,
    run: &Run,
    intent: &str,
    ordinal: u64,
    now_iso: &str,
) -> Result<TurnItem, DeciderError> {
    Ok(TurnItem {
        base: TurnItemBase {
            deferred_work: None,
            tool_non_execution_kind: None,
            tool_surface: None,
            tool_icon: None,
            tool_source: None,
            id: TurnItemId::new(message_item_id(&message.created_at, message.id.as_str()))
                .map_err(|err| DeciderError::InvalidId(err.to_string()))?,
            thread_id: message.thread_id.clone(),
            run_id: Some(run.id.clone()),
            node_id: None,
            provider_thread_id: None,
            provider_turn_id: None,
            native_item_ref: None,
            parent_item_id: None,
            ordinal,
            status: TurnItemStatus::Completed,
            title: None,
            started_at: Some(message.created_at.clone()),
            completed_at: Some(message.created_at.clone()),
            updated_at: now_iso.to_owned(),
        },
        kind: TurnItemKind::UserMessage {
            created_by: message.created_by,
            creation_source: message.creation_source,
            message_id: message.id.clone(),
            scheduled_task_id: message.scheduled_task_id.clone(),
            sender_thread_id: message.sender_thread_id.clone(),
            linked_sender: message
                .linked_sender
                .as_ref()
                .and_then(|sender| serde_json::to_value(sender).ok()),
            idle_compaction: message.idle_compaction.clone(),
            workflow_script: message.workflow_script,
            fresh_context: run.fresh_context,
            input_intent: intent.to_owned(),
            text: message.text.clone(),
            text_omitted: None,
            context: message.context.clone(),
            attachments: message.attachments.clone(),
            model_switch: None,
        },
    })
}

/// Rows with the same ordinal sort by id: after a provider's `item-…`, then by time sent.
/// The repair of saved chats builds the same id.
pub(crate) fn message_item_id(sent_at: &str, message_id: &str) -> String {
    format!("turn-item:message:{sent_at}:{message_id}")
}
