use super::{Result, invalid};
use legion_contracts::workflow_board::objective::ObjectiveDispatch;
use rusqlite::{Connection, params};

pub(super) fn retire_retried_terminal_attempt(
    conn: &Connection,
    dispatch: &ObjectiveDispatch,
) -> Result<bool> {
    let eligible: bool = conn.query_row(
        "SELECT EXISTS (
          SELECT 1 FROM workflow_board_stage_runs stage
          JOIN workflow_board_cards card ON card.card_id=stage.card_id
          JOIN workflow_board_tasks task ON task.card_id=stage.card_id AND task.task_id=stage.task_id
          JOIN orchestration_v2_thread_launch_workflows launch
            ON launch.command_id=stage.stable_launch_key AND launch.project_id=card.project_id
          WHERE stage.card_id=?1 AND stage.task_id=?2 AND stage.stable_launch_key=?3
            AND stage.stage='execute' AND stage.status IN ('completed','failed','cancelled','interrupted')
            AND stage.ended_at IS NOT NULL AND stage.thread_id=launch.thread_id
            AND launch.status='committed' AND launch.setup_committed=1
            AND launch.thread_committed=1 AND launch.message_committed=1
            AND task.status='todo' AND task.active_stage_run_id IS NULL
            AND EXISTS (
              SELECT 1 FROM workflow_board_revisions revision
              WHERE revision.card_id=stage.card_id AND revision.revision>stage.card_revision
                AND revision.kind='step_retried' AND revision.actor_kind='client'
                AND json_valid(revision.payload_json)
                AND json_extract(revision.payload_json,'$.stepKind')='task'
                AND json_extract(revision.payload_json,'$.targetId')=stage.task_id
            )
            AND EXISTS (
              SELECT 1 FROM orchestration_v2_projection_runs run
              WHERE run.thread_id IN (stage.thread_id,launch.thread_id)
            )
            AND NOT EXISTS (
              SELECT 1 FROM orchestration_v2_projection_runs run
              WHERE run.thread_id IN (stage.thread_id,launch.thread_id)
                AND run.status NOT IN ('completed','failed','interrupted')
            )
            AND EXISTS (
              SELECT 1 FROM orchestration_v2_effect_outbox effect
              WHERE effect.thread_id IN (stage.thread_id,launch.thread_id)
                AND effect.effect_type IN ('provider-turn.start','provider-turn.restart')
            )
            AND NOT EXISTS (
              SELECT 1 FROM orchestration_v2_effect_outbox effect
              WHERE effect.thread_id IN (stage.thread_id,launch.thread_id)
                AND effect.effect_type IN ('provider-turn.start','provider-turn.restart')
                AND effect.status NOT IN ('succeeded','failed','cancelled')
            )
        )",
        params![dispatch.card_id,dispatch.task_id,dispatch.stable_launch_key], |row|row.get(0),
    )?;
    if !eligible {
        return Ok(false);
    }
    let changed = conn.execute(
        "UPDATE workflow_objective_dispatches SET state='failed'
         WHERE objective_id=?1 AND sequence=?2 AND stable_launch_key=?3 AND state='reserved'",
        params![
            dispatch.objective_id,
            dispatch.sequence,
            dispatch.stable_launch_key
        ],
    )?;
    if changed != 1 {
        return Err(invalid(
            "The prior objective attempt changed; refresh before resuming",
        ));
    }
    Ok(true)
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
