use crate::decider::{
    message_ops::make_run_event,
    queue_ops::decide_pop_next_queued_run,
    thread_ops::{is_run_active, require_live_thread},
    types::{CommandDecision, DeciderError},
};
use crate::sink::projection_apply::DeciderThreadState;
use legion_contracts::ids::{CommandId, RunId, ThreadId};
use legion_contracts::orchestration::RunStatus;

pub(super) fn decide_resume(
    state: &DeciderThreadState,
    command_id: &CommandId,
    thread_id: &ThreadId,
    selected: Option<&RunId>,
    now: &str,
) -> Result<CommandDecision, DeciderError> {
    let thread = require_live_thread(state, thread_id)?;
    let active = state
        .runs
        .iter()
        .any(|run| run.status != RunStatus::Queued && is_run_active(run));
    if selected.is_some() && active {
        return Err(DeciderError::Conflict(
            "Thread still has active work.".to_owned(),
        ));
    }
    if let Some(id) = selected
        && !state
            .runs
            .iter()
            .any(|run| &run.id == id && run.status == RunStatus::Queued)
    {
        return Err(DeciderError::InvalidRunState(
            "Selected run is no longer queued.".to_owned(),
        ));
    }
    let mut ready = state.clone();
    let mut changed = Vec::new();
    for run in &mut ready.runs {
        if run.status == RunStatus::Queued && selected.is_none_or(|id| &run.id == id) {
            run.queue_held = Some(false);
            changed.push(run.clone());
        } else if selected.is_some() && run.status == RunStatus::Queued {
            run.queue_held = Some(true);
        }
    }
    let mut decision = CommandDecision {
        command_id: command_id.clone(),
        command_type: if selected.is_some() {
            "queued-run.start"
        } else {
            "queue.resume"
        }
        .to_owned(),
        thread_id: thread_id.clone(),
        events: Vec::new(),
        outbox_effects: Vec::new(),
        rollback_intent: None,
        resulting_thread: Some(thread),
    };
    let started = if !active && !changed.is_empty() {
        let popped = decide_pop_next_queued_run(&ready, command_id, thread_id, now)?;
        let id = popped
            .outbox_effects
            .first()
            .and_then(|effect| match &effect.request {
                crate::outbox::OutboxEffectRequest::ProviderTurnStart { run_id } => {
                    Some(run_id.clone())
                }
                _ => None,
            });
        decision.events = popped.events;
        decision.outbox_effects = popped.outbox_effects;
        id
    } else {
        None
    };
    for run in changed {
        if started.as_ref() != Some(&run.id) {
            decision.events.push(make_run_event(
                command_id,
                decision.events.len(),
                now,
                "run.updated",
                run,
            )?);
        }
    }
    Ok(decision)
}
