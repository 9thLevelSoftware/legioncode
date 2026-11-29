use crate::workflow_board_types::internal;
use legion_contracts::{
    ids::{ProviderTurnId, RunAttemptId},
    workflow_board::{
        WorkflowBoardAttemptUsageRow as Row, WorkflowBoardLaterAttemptUsage as Usage,
        WorkflowBoardRequestError, WorkflowBoardStageRunLink,
        WorkflowBoardStageUsageStatus as Status,
    },
};
use rusqlite::{Connection, params};
use serde_json::Value;
const LIMIT: usize = 4;

type Evidence = (
    String,
    u64,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);

pub(super) fn read(
    conn: &Connection,
    stage: &WorkflowBoardStageRunLink,
    run: &str,
) -> Result<Option<Usage>, WorkflowBoardRequestError> {
    let Some(thread) = &stage.thread_id else {
        return Ok(None);
    };
    let mut statement=conn.prepare_cached("SELECT a.attempt_id,a.attempt_ordinal,t.provider_turn_id,t.status,a.status,CASE WHEN json_valid(t.payload_json) THEN CASE WHEN json_type(t.payload_json,'$.turnTokenUsage')='object' AND length(CAST(json_extract(t.payload_json,'$.turnTokenUsage') AS BLOB))<=16384 THEN json_extract(t.payload_json,'$.turnTokenUsage') END END FROM orchestration_v2_projection_runs r JOIN orchestration_v2_projection_threads thread ON thread.thread_id=r.thread_id AND thread.project_id=?4 JOIN orchestration_v2_projection_run_attempts a ON a.run_id=r.run_id AND a.thread_id=r.thread_id LEFT JOIN orchestration_v2_projection_nodes n ON n.node_id=a.root_node_id AND n.thread_id=a.thread_id AND n.run_id=a.run_id AND n.kind='root_turn' AND n.parent_node_id IS NULL AND n.root_node_id=n.node_id AND n.provider_thread_id=a.provider_thread_id AND n.provider_turn_id=a.provider_turn_id LEFT JOIN orchestration_v2_projection_provider_turns t ON t.provider_turn_id=a.provider_turn_id AND t.run_attempt_id=a.attempt_id AND t.thread_id=a.thread_id AND t.node_id=n.node_id AND t.provider_thread_id=a.provider_thread_id AND coalesce(a.provider_instance_id,a.provider)=?3 AND (SELECT count(*) FROM orchestration_v2_projection_run_attempts other WHERE other.run_id=a.run_id AND other.attempt_ordinal=a.attempt_ordinal)=1 WHERE r.run_id=?1 AND r.thread_id=?2 AND r.ordinal=1 AND coalesce(r.provider_instance_id,r.provider)=?3 AND a.attempt_ordinal BETWEEN 2 AND 9007199254740991 ORDER BY a.attempt_ordinal DESC,a.attempt_id DESC LIMIT ?5").map_err(|e|internal(e.to_string()))?;
    let evidence: Vec<Evidence> = statement
        .query_map(
            params![
                run,
                thread.as_str(),
                stage.model_selection.instance_id.as_str(),
                stage.project_id.as_str(),
                LIMIT + 1
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .map_err(|e| internal(e.to_string()))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| internal(e.to_string()))?;
    if evidence.is_empty() {
        return Ok(None);
    }
    let mut usage = Usage {
        truncated: evidence.len() > LIMIT,
        rows: vec![],
    };
    for (attempt, ordinal, turn, turn_status, attempt_status, raw) in
        evidence.into_iter().take(LIMIT)
    {
        let Ok(attempt) = RunAttemptId::new(attempt) else {
            usage.truncated = true;
            continue;
        };
        let mut counts = super::unknown_stage_row(stage);
        let turn = turn.and_then(|id| ProviderTurnId::new(id).ok());
        if turn.is_some()
            && let Some(value) = raw.and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        {
            super::apply_provider_counts(&mut counts, &value, turn_status.as_deref());
            if counts.status == Status::Complete && attempt_status != "completed" {
                counts.status = Status::Partial;
            }
        }
        usage.rows.push(Row {
            attempt_ordinal: ordinal,
            run_attempt_id: attempt,
            provider_turn_id: turn,
            status: counts.status,
            input_tokens: counts.input_tokens,
            output_tokens: counts.output_tokens,
            has_subagents: counts.has_subagents,
        });
    }
    usage.rows.reverse();
    Ok(Some(usage))
}
