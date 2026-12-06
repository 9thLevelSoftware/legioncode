//! Waits for a server-authored launch to finish binding before managed credentials are considered.
use crate::{
    error::ServerRuntimeError,
    workflow_board_locks::{CardLockGuard, acquire_card_lock_ref},
};
use legion_orchestrator::Orchestrator;
use rusqlite::OptionalExtension as _;

pub(crate) async fn await_binding(
    orchestrator: &Orchestrator,
    thread: &str,
) -> Result<Option<CardLockGuard>, ServerRuntimeError> {
    let card: Option<String> = {
        let conn = orchestrator.sink().db().lock().map_err(|_| {
            ServerRuntimeError::Persistence("Spec readiness database lock unavailable".into())
        })?;
        conn.query_row("WITH thread AS (
          SELECT project_id,CASE WHEN json_valid(payload_json) THEN payload_json ELSE '{}' END AS body
          FROM orchestration_v2_projection_threads WHERE thread_id=?1 AND deleted_at IS NULL
        ), candidate AS (
          SELECT workflow.*,CASE WHEN json_valid(workflow.input_json) THEN workflow.input_json ELSE '{}' END AS input
          FROM workflow_runs workflow JOIN thread ON workflow.run_id=json_extract(thread.body,'$.workflowRun.runId')
          WHERE workflow.workflow IN ('workflowBoard.spec','workflowBoard.plan')
        ) SELECT card.card_id FROM thread JOIN candidate
          JOIN workflow_board_stage_runs stage ON stage.stable_launch_key=candidate.idempotency_key
          JOIN workflow_board_cards card ON card.card_id=stage.card_id
          WHERE json_extract(thread.body,'$.createdBy')='system'
            AND json_extract(thread.body,'$.creationSource')='server'
            AND json_extract(thread.body,'$.workflowRun.workflow')=candidate.workflow
            AND json_extract(thread.body,'$.workflowRun.step')=stage.stage
            AND json_extract(candidate.input,'$.cardId')=card.card_id
            AND json_extract(candidate.input,'$.projectId')=card.project_id
            AND json_extract(candidate.input,'$.stableLaunchKey')=stage.stable_launch_key
            AND thread.project_id=card.project_id AND card.stage=stage.stage AND card.archived_at IS NULL
            AND candidate.workflow='workflowBoard.' || stage.stage AND stage.stage IN ('spec','plan') AND stage.status IN ('pending','launching','running')
            AND NOT EXISTS (SELECT 1 FROM workflow_board_stage_runs newer WHERE newer.card_id=card.card_id AND newer.stage=stage.stage AND newer.attempt>stage.attempt)
          LIMIT 1",[thread],|row|row.get(0)).optional().map_err(|_|ServerRuntimeError::Persistence("Spec readiness identity cannot be read".into()))?
    };
    Ok(match card {
        Some(card) => Some(acquire_card_lock_ref(orchestrator, &card).await),
        None => None,
    })
}
