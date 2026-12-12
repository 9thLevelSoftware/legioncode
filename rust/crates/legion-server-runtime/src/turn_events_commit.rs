//! Atomic provider commits and interrupted-run guards.

use crate::error::ServerRuntimeError;
use legion_contracts::ids::{CommandId, ThreadId};
use legion_contracts::orchestration::{DomainEvent, DomainEventPayload, RunStatus};
use legion_orchestrator::outbox::PendingOutboxEffect;
use legion_orchestrator::sink::{CommitCommandInput, EventSink};
use uuid::Uuid;

/// Commit a batch of orchestration domain events and pending outbox effects atomically.
pub fn commit_runtime_events(
    sink: &EventSink,
    thread_id: &ThreadId,
    command_type: &str,
    now_iso: &str,
    events: Vec<DomainEvent>,
    outbox_effects: Vec<PendingOutboxEffect>,
) -> Result<(), ServerRuntimeError> {
    let command_id = CommandId::new(format!("cmd-rt-{}", Uuid::new_v4()))
        .map_err(|e| ServerRuntimeError::Persistence(e.to_string()))?;
    let input = CommitCommandInput {
        command_id,
        command_type: command_type.to_owned(),
        thread_id: thread_id.clone(),
        actor_kind: "server".to_owned(),
        causation_event_id: None,
        correlation_id: None,
        now_iso: now_iso.to_owned(),
        events,
        outbox_effects,
    };
    sink.with_tx(|tx| {
        for event in &input.events {
            let Some(run_id) = &event.run_id else {
                continue;
            };
            let Some(current) = legion_orchestrator::sink::projection_apply::load_run_projection(
                tx.conn()?,
                run_id,
            )?
            else {
                continue;
            };
            if matches!(
                current.status,
                RunStatus::Interrupted | RunStatus::Cancelled
            ) && !input.events.iter().any(|candidate| {
                matches!(
                    &candidate.payload,
                    DomainEventPayload::RunUpdated { run, .. }
                        if run.id == current.id && run.status == current.status
                )
            }) {
                return Ok(());
            }
        }
        tx.commit_command(&input)?;
        Ok(())
    })?;
    Ok(())
}
