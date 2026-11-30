//! Read-only accounting from exact native stage and provider-turn identities.

use legion_contracts::ids::{ProviderTurnId, RunAttemptId, RunId};
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardStageRunLink, WorkflowBoardStageRunStage,
    WorkflowBoardStageUsage, WorkflowBoardStageUsageRow, WorkflowBoardStageUsageScope as Scope,
    WorkflowBoardStageUsageStatus as Status,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::workflow_board_types::internal;

const RECENT_STAGE_LIMIT: usize = 20;
const MAX_SAFE_TOKENS: u64 = 9_007_199_254_740_991;
#[path = "workflow_board_usage_attempts.rs"]
mod later;

pub(crate) fn read(
    conn: &Connection,
    stages: &[WorkflowBoardStageRunLink],
) -> Result<WorkflowBoardStageUsage, WorkflowBoardRequestError> {
    let rows = stages
        .iter()
        .rev()
        .take(RECENT_STAGE_LIMIT)
        .map(|stage| read_stage(conn, stage))
        .collect::<Result<_, _>>()?;
    Ok(WorkflowBoardStageUsage {
        rows,
        truncated: stages.len() > RECENT_STAGE_LIMIT,
    })
}

struct ProviderEvidence {
    run: String,
    attempt: Option<String>,
    turn: Option<String>,
    turn_status: Option<String>,
    usage: Option<String>,
}

fn read_stage(
    conn: &Connection,
    stage: &WorkflowBoardStageRunLink,
) -> Result<WorkflowBoardStageUsageRow, WorkflowBoardRequestError> {
    let mut row = unknown_stage_row(stage);
    let Some(evidence) = evidence(conn, stage)? else {
        return Ok(row);
    };
    row.later_attempts = later::read(conn, stage, &evidence.run)?;
    row.orchestration_run_id = RunId::new(evidence.run).ok();
    row.run_attempt_id = evidence.attempt.and_then(|id| RunAttemptId::new(id).ok());
    row.provider_turn_id = evidence.turn.and_then(|id| ProviderTurnId::new(id).ok());
    let usage = evidence
        .usage
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    if let Some(usage) = usage
        && row.orchestration_run_id.is_some()
        && row.provider_turn_id.is_some()
    {
        apply_provider_counts(&mut row, &usage, evidence.turn_status.as_deref());
    }
    Ok(row)
}

fn unknown_stage_row(stage: &WorkflowBoardStageRunLink) -> WorkflowBoardStageUsageRow {
    WorkflowBoardStageUsageRow {
        later_attempts: None,
        stage_run_id: stage.id.clone(),
        scope: Scope::InitialProviderAttemptMainAgent,
        status: Status::Unknown,
        orchestration_run_id: None,
        run_attempt_id: None,
        provider_turn_id: None,
        input_tokens: None,
        output_tokens: None,
        has_subagents: None,
    }
}

fn evidence(
    conn: &Connection,
    stage: &WorkflowBoardStageRunLink,
) -> Result<Option<ProviderEvidence>, WorkflowBoardRequestError> {
    let (Some(workflow_run), Some(thread)) = (&stage.run_id, &stage.thread_id) else {
        return Ok(None);
    };
    let (workflow_name, step) = match stage.stage {
        WorkflowBoardStageRunStage::Spec => (legion_workflows::WORKFLOW_BOARD_SPEC_NAME, "spec"),
        WorkflowBoardStageRunStage::Plan => (legion_workflows::WORKFLOW_BOARD_PLAN_NAME, "plan"),
        WorkflowBoardStageRunStage::Execute => {
            (legion_workflows::WORKFLOW_BOARD_EXECUTE_NAME, "execute")
        }
        WorkflowBoardStageRunStage::Review => {
            (legion_workflows::WORKFLOW_BOARD_REVIEW_NAME, "review")
        }
        WorkflowBoardStageRunStage::Ship => return Ok(None),
    };
    conn.prepare_cached(
        "SELECT run.run_id, attempt.attempt_id, turn.provider_turn_id, turn.status,
                CASE WHEN json_valid(turn.payload_json) THEN
                     CASE WHEN json_type(turn.payload_json, '$.turnTokenUsage') = 'object'
                          THEN json_extract(turn.payload_json, '$.turnTokenUsage') END
                END
         FROM workflow_runs workflow
         JOIN workflow_steps step ON step.run_id = workflow.run_id AND step.name = ?4
              AND step.kind = 'agent' AND step.thread_id = ?5
         JOIN orchestration_v2_projection_threads thread ON thread.thread_id = step.thread_id
              AND thread.project_id = ?6
         JOIN orchestration_v2_projection_runs run ON run.run_id = step.turn_id
              AND run.thread_id = thread.thread_id AND run.ordinal = 1
              AND coalesce(run.provider_instance_id, run.provider) = ?7
         LEFT JOIN orchestration_v2_projection_run_attempts attempt ON attempt.run_id = run.run_id
              AND attempt.thread_id = thread.thread_id AND attempt.attempt_ordinal = 1
              AND coalesce(attempt.provider_instance_id, attempt.provider) = ?7
         LEFT JOIN orchestration_v2_projection_nodes native ON attempt.attempt_id IS NULL
              AND native.node_id = 'node-' || run.run_id AND native.run_id = run.run_id
              AND native.thread_id = thread.thread_id AND native.kind = 'root_turn'
              AND native.parent_node_id IS NULL AND native.root_node_id = native.node_id
              AND native.provider_turn_id = 'pturn-' || run.run_id
              AND json_valid(run.payload_json)
              AND CASE WHEN json_valid(run.payload_json) THEN json_extract(run.payload_json, '$.activeAttemptId') END IS NULL
              AND NOT EXISTS (
                  SELECT 1 FROM orchestration_v2_projection_run_attempts any_attempt
                  WHERE any_attempt.run_id = run.run_id
              )
              AND (
                  SELECT count(*) = 1 AND max(CASE WHEN effect.effect_type = 'provider-turn.start'
                         AND effect.attempt_count = 1 AND effect.status IN ('running', 'succeeded')
                         THEN 1 ELSE 0 END) = 1
                  FROM orchestration_v2_effect_outbox effect
                  WHERE effect.thread_id = thread.thread_id
                    AND effect.effect_type IN ('provider-turn.start', 'provider-turn.restart')
                    AND CASE WHEN json_valid(effect.payload_json) THEN json_extract(effect.payload_json, '$.runId') END = run.run_id
              )
         LEFT JOIN orchestration_v2_projection_provider_turns turn
              ON turn.provider_turn_id = coalesce(attempt.provider_turn_id, native.provider_turn_id)
              AND turn.thread_id = thread.thread_id AND turn.run_attempt_id IS attempt.attempt_id
              AND turn.node_id = coalesce(attempt.root_node_id, native.node_id)
              AND turn.provider_thread_id = coalesce(attempt.provider_thread_id, native.provider_thread_id)
         WHERE workflow.run_id = ?1 AND workflow.idempotency_key = ?2 AND workflow.workflow = ?3",
    ).and_then(|mut statement| statement.query_row(
        params![workflow_run.as_str(), stage.stable_launch_key, workflow_name, step,
            thread.as_str(), stage.project_id.as_str(), stage.model_selection.instance_id.as_str()],
        |row| Ok(ProviderEvidence {
            run: row.get(0)?, attempt: row.get(1)?, turn: row.get(2)?,
            turn_status: row.get(3)?, usage: row.get(4)?,
        }),
    ).optional()).map_err(|error| internal(error.to_string()))
}

fn apply_provider_counts(
    row: &mut WorkflowBoardStageUsageRow,
    usage: &Value,
    turn_status: Option<&str>,
) {
    if usage["usageScope"] != "main_agent" || usage["localCommand"].as_bool() == Some(true) {
        return;
    }
    // The legacy native sink marked plain counts complete even for zero-filled or incremental usage frames.
    let legacy = usage["hasSubagents"].as_bool() != Some(true)
        && usage["models"].as_array().is_none_or(Vec::is_empty)
        && !usage["otherUsage"].is_object()
        && [
            "cachedInputTokens",
            "cacheCreationTokens",
            "reasoningTokens",
        ]
        .iter()
        .all(|key| usage[key].as_u64().is_none());
    row.has_subagents = (!legacy).then(|| usage["hasSubagents"].as_bool()).flatten();
    let provider_status = usage["usageStatus"].as_str();
    if !matches!(provider_status, Some("complete" | "partial")) {
        return;
    }
    let count = |key: &str| {
        usage[key]
            .as_u64()
            .filter(|value| *value <= MAX_SAFE_TOKENS && (!legacy || *value > 0))
    };
    row.input_tokens = count("inputTokens");
    row.output_tokens = count("outputTokens");
    row.status = match (row.input_tokens, row.output_tokens) {
        (Some(_), Some(_))
            if !legacy
                && provider_status == Some("complete")
                && turn_status == Some("completed") =>
        {
            Status::Complete
        }
        (None, None) => Status::Unknown,
        _ => Status::Partial,
    };
}
