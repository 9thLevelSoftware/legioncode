//! Projection query helpers loading materialized thread, run, and message records.

use std::collections::{HashMap, HashSet};

use legion_contracts::ids::{CheckpointId, MessageId, RunId, ThreadId};
use legion_contracts::orchestration::{AppThread, ConversationMessage, Run};
use rusqlite::{Connection, OptionalExtension, params};

use crate::sink::projection_apply::DeciderThreadState;
use crate::sink::types::SinkError;

/// Loads the materialized [`AppThread`] row from `orchestration_v2_projection_threads`.
pub fn load_thread_projection(
    conn: &Connection,
    thread_id: &ThreadId,
) -> Result<Option<AppThread>, SinkError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM orchestration_v2_projection_threads WHERE thread_id = ?1",
            params![thread_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|json| serde_json::from_str::<AppThread>(&json))
        .transpose()
        .map_err(|err| SinkError::Codec(err.to_string()))
}

/// Loads all materialized [`Run`] rows for `thread_id` ordered by `ordinal ASC`.
pub fn load_thread_runs(conn: &Connection, thread_id: &ThreadId) -> Result<Vec<Run>, SinkError> {
    let mut stmt = conn.prepare(
        "SELECT payload_json
         FROM orchestration_v2_projection_runs
         WHERE thread_id = ?1
         ORDER BY ordinal ASC",
    )?;
    let rows = stmt
        .query_map(params![thread_id.as_str()], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|json| serde_json::from_str::<Run>(&json))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| SinkError::Codec(err.to_string()))
}

/// Loads a single materialized [`Run`] row from `orchestration_v2_projection_runs`.
pub fn load_run_projection(conn: &Connection, run_id: &RunId) -> Result<Option<Run>, SinkError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM orchestration_v2_projection_runs WHERE run_id = ?1",
            params![run_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|json| serde_json::from_str::<Run>(&json))
        .transpose()
        .map_err(|err| SinkError::Codec(err.to_string()))
}

/// Loads all materialized [`ConversationMessage`] rows for `thread_id` keyed by [`MessageId`].
pub fn load_thread_messages(
    conn: &Connection,
    thread_id: &ThreadId,
) -> Result<HashMap<MessageId, ConversationMessage>, SinkError> {
    let mut stmt = conn.prepare(
        "SELECT payload_json
         FROM orchestration_v2_projection_messages
         WHERE thread_id = ?1",
    )?;
    let rows = stmt
        .query_map(params![thread_id.as_str()], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = HashMap::with_capacity(rows.len());
    for json in rows {
        let msg: ConversationMessage =
            serde_json::from_str(&json).map_err(|err| SinkError::Codec(err.to_string()))?;
        out.insert(msg.id.clone(), msg);
    }
    Ok(out)
}

/// Loads [`DeciderThreadState`] for `thread_id` from projections and checkpoint events.
pub fn load_decider_state(
    conn: &Connection,
    thread_id: &ThreadId,
) -> Result<DeciderThreadState, SinkError> {
    let thread = load_thread_projection(conn, thread_id)?;
    let runs = load_thread_runs(conn, thread_id)?;
    let mut known_checkpoints = load_known_checkpoints(conn, thread_id)?;
    for run in &runs {
        if let Some(cp_id) = &run.checkpoint_id {
            known_checkpoints.insert(cp_id.clone());
        }
    }
    let child_threads = load_child_threads(conn, thread_id)?;
    let messages_by_id = load_thread_messages(conn, thread_id)?;
    let runtime_requests = load_runtime_requests(conn, thread_id)?;
    let last_item_ordinal: i64 = conn.query_row(
        "SELECT coalesce(max(ordinal), 0) FROM orchestration_v2_projection_turn_items
         WHERE thread_id = ?1",
        params![thread_id.as_str()],
        |row| row.get(0),
    )?;
    Ok(DeciderThreadState {
        thread,
        runs,
        known_checkpoints,
        child_threads,
        messages_by_id,
        runtime_requests,
        has_active_terminal_subprocess: false,
        last_item_ordinal: u64::try_from(last_item_ordinal).unwrap_or(0),
    })
}

fn load_runtime_requests(
    conn: &Connection,
    thread_id: &ThreadId,
) -> Result<
    HashMap<
        legion_contracts::ids::RuntimeRequestId,
        legion_contracts::orchestration::RuntimeRequest,
    >,
    SinkError,
> {
    let mut statement = conn.prepare("SELECT payload_json FROM orchestration_v2_projection_runtime_requests WHERE thread_id = ?1")?;
    let rows = statement.query_map([thread_id.as_str()], |row| row.get::<_, String>(0))?;
    let mut requests = HashMap::new();
    for row in rows {
        let request: legion_contracts::orchestration::RuntimeRequest =
            serde_json::from_str(&row?).map_err(|error| SinkError::Codec(error.to_string()))?;
        requests.insert(request.id.clone(), request);
    }
    Ok(requests)
}

fn load_known_checkpoints(
    conn: &Connection,
    thread_id: &ThreadId,
) -> Result<HashSet<CheckpointId>, SinkError> {
    let mut stmt = conn.prepare(
        "SELECT checkpoint_id FROM orchestration_v2_projection_checkpoints WHERE thread_id = ?1
         UNION ALL SELECT json_extract(payload_json,'$.id') FROM orchestration_events
         WHERE stream_id = ?1 AND event_type = 'checkpoint.captured'
           AND json_extract(payload_json,'$.scopeId') = 'root'",
    )?;
    let mut set = HashSet::new();
    for id in stmt.query_map([thread_id.as_str()], |row| row.get::<_, String>(0))? {
        set.insert(CheckpointId::new(id?).map_err(|e| SinkError::Codec(e.to_string()))?);
    }
    Ok(set)
}

fn load_child_threads(
    conn: &Connection,
    parent_thread_id: &ThreadId,
) -> Result<Vec<AppThread>, SinkError> {
    let mut stmt = conn.prepare(
        "SELECT payload_json
         FROM orchestration_v2_projection_threads
         WHERE deleted_at IS NULL
           AND json_extract(payload_json, '$.lineage.parentThreadId') = ?1",
    )?;
    let rows = stmt
        .query_map(params![parent_thread_id.as_str()], |row| {
            row.get::<_, String>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|json| serde_json::from_str::<AppThread>(&json))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| SinkError::Codec(err.to_string()))
}
