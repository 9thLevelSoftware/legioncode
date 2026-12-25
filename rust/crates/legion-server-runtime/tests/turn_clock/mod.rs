//! Checks shared by the provider paths: a turn is saved with the times it really started and ended.

use legion_contracts::ids::ThreadId;
use legion_contracts::orchestration::{DomainEventPayload, RunStatus};
use legion_orchestrator::Orchestrator;

/// Nothing may be recorded as happening before an event that was already saved, so a turn cannot
/// end at the moment it began.
pub fn assert_turn_times(
    orchestrator: &Orchestrator,
    thread_id: &ThreadId,
) -> Result<(), Box<dyn std::error::Error>> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let events = legion_orchestrator::sink::event_codec::load_thread_events(&conn, thread_id, 0)?;
    let mut latest = String::new();
    let mut run_started = None;
    let mut node_started = None;
    let mut ended = 0;
    for row in &events {
        let at = &row.event.occurred_at;
        assert!(
            *at >= latest,
            "event {} at {at} was saved after one at {latest}",
            row.sequence
        );
        latest.clone_from(at);
        match &row.event.payload {
            DomainEventPayload::NodeUpdated(node) if node.completed_at.is_none() => {
                node_started.clone_from(&node.started_at);
            }
            DomainEventPayload::NodeUpdated(node) => assert_eq!(node.started_at, node_started),
            DomainEventPayload::RunUpdated { run, .. } if run.status == RunStatus::Running => {
                run_started.clone_from(&run.started_at);
            }
            DomainEventPayload::RunUpdated { run, .. } if run.completed_at.is_some() => {
                ended += 1;
                assert_eq!(run.started_at, run_started);
            }
            _ => {}
        }
    }
    assert!(ended > 0, "the turn never ended");
    Ok(())
}
