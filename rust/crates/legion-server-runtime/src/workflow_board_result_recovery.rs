use crate::{ProjectWorkflowBoardService, workflow_board_locks::acquire_card_lock};
use legion_workflows::types::{SignalAddress, SignalDelivery};
use rusqlite::{Connection, params};

const PAGE: usize = 64;
const SELECT: &str =
    "SELECT stage.id,stage.card_id,card.project_id,stage.workflow_run_id,task.status,
            stage.thread_id,substr(cache.payload_json,1,16385)
 FROM workflow_board_stage_runs stage
 JOIN workflow_board_tasks task ON task.card_id=stage.card_id AND task.task_id=stage.task_id
   AND task.active_stage_run_id=stage.id
 JOIN workflow_board_cards card ON card.card_id=stage.card_id
 JOIN workflow_runs run ON run.run_id=stage.workflow_run_id
   AND run.workflow='workflowBoard.execute' AND run.version=1
   AND run.status IN ('running','waiting') AND run.ended_at IS NULL
 JOIN workflow_steps step ON step.run_id=run.run_id AND step.name='execute'
   AND step.thread_id=stage.thread_id
 JOIN workflow_engine_journal cache ON cache.run_id=run.run_id
   AND cache.entry_key='agent/execute/0/start' AND cache.status='completed'
 JOIN workflow_waits wait ON wait.run_id=run.run_id AND wait.name='await_execute_completion'
   AND wait.signalled_at IS NULL AND wait.woke_json IS NULL
 WHERE stage.stage='execute' AND stage.ended_at IS NOT NULL
   AND ((stage.status='completed' AND task.status='completed')
        OR (stage.status='failed' AND task.status IN ('failed','blocked')))
   AND json_extract(CASE WHEN json_valid(run.input_json) THEN run.input_json ELSE '{}' END,'$.cardId')=stage.card_id
   AND json_extract(CASE WHEN json_valid(run.input_json) THEN run.input_json ELSE '{}' END,'$.projectId')=card.project_id
   AND json_extract(CASE WHEN json_valid(run.input_json) THEN run.input_json ELSE '{}' END,'$.taskId')=stage.task_id
   AND json_extract(CASE WHEN json_valid(run.input_json) THEN run.input_json ELSE '{}' END,'$.stableLaunchKey')=stage.stable_launch_key
   AND stage.id>?1 AND (?2 IS NULL OR stage.id=?2)
 ORDER BY stage.id LIMIT ?3";

struct Pending {
    stage: String,
    card: String,
    project: String,
    workflow: String,
    outcome: String,
    thread: String,
    cached_start: Option<String>,
}
impl Pending {
    // Workflow replay revisits agent start before its wait; an absent cache could invoke the driver.
    fn replay_is_closed(&self) -> bool {
        self.cached_start
            .as_deref()
            .filter(|raw| raw.len() <= 16384)
            .and_then(|raw| serde_json::from_str::<legion_workflows::traits::AgentTurn>(raw).ok())
            .is_some_and(|turn| {
                turn.thread_id == self.thread && !turn.turn_id.is_empty() && turn.failed.is_none()
            })
    }
}
fn pending(conn: &Connection, after: &str, exact: Option<&str>) -> rusqlite::Result<Vec<Pending>> {
    conn.prepare_cached(SELECT)?
        .query_map(params![after, exact, PAGE], |row| {
            Ok(Pending {
                stage: row.get(0)?,
                card: row.get(1)?,
                project: row.get(2)?,
                workflow: row.get(3)?,
                outcome: row.get(4)?,
                thread: row.get(5)?,
                cached_start: row.get(6)?,
            })
        })?
        .collect()
}

pub(crate) async fn recover_execute_waits(board: &ProjectWorkflowBoardService) {
    let Some(manager) = board.workflow_manager_ref() else {
        return;
    };
    let mut after = String::new();
    loop {
        let rows = {
            let Ok(conn) = board.orchestrator_ref().sink().db().lock() else {
                return;
            };
            let Ok(rows) = pending(&conn, &after, None) else {
                return;
            };
            rows
        };
        if rows.is_empty() {
            return;
        }
        let full = rows.len() == PAGE;
        for row in rows {
            after.clone_from(&row.stage);
            let _guard = acquire_card_lock(board.orchestrator_ref(), &row.card).await;
            let current = {
                let Ok(conn) = board.orchestrator_ref().sink().db().lock() else {
                    return;
                };
                let Ok(mut exact) = pending(&conn, "", Some(&row.stage)) else {
                    continue;
                };
                exact.pop()
            };
            let Some(current) = current else { continue };
            if !current.replay_is_closed() {
                continue;
            }
            if matches!(
                manager
                    .engine()
                    .signal(
                        SignalAddress::Run {
                            run_id: current.workflow,
                            wait: "await_execute_completion".into()
                        },
                        serde_json::json!({"status":current.outcome}),
                        &format!("exec-{}", current.stage),
                        None,
                    )
                    .await,
                Ok(SignalDelivery::Delivered)
            ) {
                board.notify_project_change(&current.project);
            }
        }
        if !full {
            return;
        }
    }
}
