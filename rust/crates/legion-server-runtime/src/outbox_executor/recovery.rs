use crate::error::ServerRuntimeError;
use legion_contracts::ids::{CommandId, EventId, RunId, ThreadId};
use legion_contracts::orchestration::{
    DomainEvent, DomainEventPayload, ProviderApprovalDecision, RunStatus, TurnItem, TurnItemKind,
    TurnItemStatus,
};
use legion_orchestrator::sink::{
    CommitCommandInput, EventSink, SinkError, projection_apply::load_decider_state,
};
use rusqlite::{Connection, params};
use std::collections::HashSet;

pub(super) fn recover(sink: &EventSink) -> Result<(), ServerRuntimeError> {
    let now = crate::outbox_state::utc_now_iso();
    sink.with_tx(|tx| {
        let threads = {
            let mut statement = tx.conn()?.prepare("SELECT DISTINCT thread_id FROM orchestration_v2_projection_runtime_requests WHERE status = 'pending' AND json_extract(payload_json, '$.responseCapability.type') = 'live'")?;
            statement.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in threads {
            let thread = ThreadId::new(id).map_err(|error| SinkError::Codec(error.to_string()))?;
            let (events, interrupted) = expire_thread(tx.conn()?, &thread, &now)?;
            tx.commit_command(&CommitCommandInput {
                command_id: CommandId::new(format!("approval-recovery-{}", uuid::Uuid::new_v4())).map_err(|error| SinkError::Codec(error.to_string()))?,
                command_type:"runtime.approval-recovery".to_owned(),thread_id:thread.clone(),actor_kind:"system".to_owned(),
                causation_event_id:None,correlation_id:None,now_iso:now.clone(),outbox_effects:Vec::new(),events,
            })?;
            for run in interrupted {
                tx.conn()?.execute("UPDATE orchestration_v2_effect_outbox SET status = 'cancelled', lease_owner = NULL, completed_at = ?1, updated_at = ?1, last_error = 'Live approval expired after server restart.' WHERE thread_id = ?2 AND status IN ('pending', 'running') AND effect_type IN ('provider-turn.start', 'provider-turn.restart') AND json_extract(payload_json, '$.runId') = ?3", params![now,thread.as_str(),run.as_str()])?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

fn expire_thread(
    conn: &Connection,
    thread: &ThreadId,
    now: &str,
) -> Result<(Vec<DomainEvent>, HashSet<RunId>), SinkError> {
    let state = load_decider_state(conn, thread)?;
    let mut events = Vec::new();
    let mut interrupted = HashSet::new();
    let mut requests = HashSet::new();
    for mut request in state.runtime_requests.into_values().filter(|request| {
        request.status == "pending"
            && request
                .response_capability
                .get("type")
                .and_then(serde_json::Value::as_str)
                == Some("live")
    }) {
        requests.insert(request.id.clone());
        if let Some(run) = state.runs.iter().find(|run| {
            run.root_node_id.as_ref() == Some(&request.node_id)
                || request.node_id.as_str() == format!("node-{}", run.id)
        }) {
            interrupted.insert(run.id.clone());
        }
        "expired".clone_into(&mut request.status);
        request.resolved_at = Some(now.to_owned());
        request.decision = Some(ProviderApprovalDecision::Cancel);
        events.push(event(
            thread,
            now,
            DomainEventPayload::RuntimeRequestUpdated(request),
        )?);
    }
    let items = {
        let mut statement = conn.prepare("SELECT payload_json FROM orchestration_v2_projection_turn_items WHERE thread_id = ?1 AND type = 'approval_request' AND status = 'waiting'")?;
        statement
            .query_map([thread.as_str()], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for json in items {
        let mut item: TurnItem =
            serde_json::from_str(&json).map_err(|error| SinkError::Codec(error.to_string()))?;
        if let TurnItemKind::ApprovalRequest { request_id, .. } = &item.kind
            && requests.contains(request_id)
        {
            if let Some(run) = &item.base.run_id {
                interrupted.insert(run.clone());
            }
            item.base.status = TurnItemStatus::Cancelled;
            item.base.completed_at = Some(now.to_owned());
            now.clone_into(&mut item.base.updated_at);
            events.push(event(
                thread,
                now,
                DomainEventPayload::TurnItemUpdated(Box::new(item)),
            )?);
        }
    }
    for mut run in state.runs {
        if interrupted.contains(&run.id)
            && matches!(
                run.status,
                RunStatus::Running
                    | RunStatus::Starting
                    | RunStatus::Waiting
                    | RunStatus::Preparing
            )
        {
            run.status = RunStatus::Interrupted;
            run.completed_at = Some(now.to_owned());
        } else if run.status == RunStatus::Queued {
            run.queue_held = Some(true);
        } else {
            continue;
        }
        events.push(event(
            thread,
            now,
            DomainEventPayload::RunUpdated {
                event_type: "run.updated".to_owned(),
                run: Box::new(run),
            },
        )?);
    }
    Ok((events, interrupted))
}

fn event(
    thread: &ThreadId,
    now: &str,
    payload: DomainEventPayload,
) -> Result<DomainEvent, SinkError> {
    Ok(DomainEvent {
        id: EventId::new(format!("approval-recovery-{}", uuid::Uuid::new_v4()))
            .map_err(|error| SinkError::Codec(error.to_string()))?,
        thread_id: thread.clone(),
        run_id: None,
        node_id: None,
        driver: None,
        provider_instance_id: None,
        raw_event_id: None,
        occurred_at: now.to_owned(),
        payload,
    })
}
