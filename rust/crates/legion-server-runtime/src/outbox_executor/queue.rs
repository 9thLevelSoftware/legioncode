use legion_contracts::ids::{CommandId, ThreadId};
use legion_contracts::orchestration::RunStatus;
use legion_orchestrator::Orchestrator;

use crate::error::ServerRuntimeError;

pub(super) async fn recover(orchestrator: &Orchestrator) -> Result<(), ServerRuntimeError> {
    let threads = {
        let conn = orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| ServerRuntimeError::Persistence("db mutex poisoned".to_owned()))?;
        let mut statement = conn.prepare("SELECT DISTINCT thread_id FROM orchestration_v2_projection_runs WHERE status = 'queued'")?;
        statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for thread in threads {
        let thread_id = ThreadId::new(thread)
            .map_err(|error| ServerRuntimeError::Persistence(error.to_string()))?;
        advance(
            orchestrator,
            &thread_id,
            &format!("recovery-{}", uuid::Uuid::new_v4()),
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn advance(
    orchestrator: &Orchestrator,
    thread_id: &ThreadId,
    effect_id: &str,
) -> Result<(), ServerRuntimeError> {
    let state = orchestrator.load_thread_state(thread_id)?;
    if state
        .thread
        .as_ref()
        .is_none_or(|thread| thread.deleted_at.is_some())
        || state.runs.iter().any(|run| {
            matches!(
                run.status,
                RunStatus::Preparing
                    | RunStatus::Starting
                    | RunStatus::Running
                    | RunStatus::Waiting
            )
        })
        || !state
            .runs
            .iter()
            .any(|run| run.status == RunStatus::Queued && run.queue_held != Some(true))
    {
        return Ok(());
    }
    let command_id = CommandId::new(format!("cmd-queue-after-{effect_id}"))
        .map_err(|error| ServerRuntimeError::Persistence(error.to_string()))?;
    match orchestrator
        .pop_next_queued_run(&command_id, thread_id, &crate::outbox_state::utc_now_iso())
        .await
    {
        Ok(_) => Ok(()),
        Err(legion_orchestrator::OrchestratorError::Decider(
            legion_orchestrator::DeciderError::Conflict(_)
            | legion_orchestrator::DeciderError::InvalidRunState(_),
        )) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
