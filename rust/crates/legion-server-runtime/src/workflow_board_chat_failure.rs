//! Ends a Spec or Plan stage that a chat was drafting when its turn failed, so the card stops
//! looking busy and a person can start the stage again.
use std::sync::Arc;

use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::link_stage_run_thread;
use legion_persistence::workflow_board_repo::types::LinkStageRunThreadInput;
use rusqlite::{Connection, OptionalExtension as _};

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_locks::acquire_card_lock;

struct FailedDraft {
    card_id: String,
    project_id: String,
    stage_run_id: String,
    reason: Option<String>,
}

/// Marks the stage `thread_id` is drafting as failed when its latest turn failed, and returns the
/// project to refresh. A completed or stopped turn leaves the stage open for the next message.
pub(crate) async fn settle_failed_draft(
    orchestrator: &Arc<Orchestrator>,
    thread_id: &str,
) -> Option<String> {
    let find = || {
        let conn = orchestrator.sink().db().lock().ok()?;
        failed_draft(&conn, thread_id).ok().flatten()
    };
    let card_id = find()?.card_id;
    let _guard = acquire_card_lock(orchestrator, &card_id).await;
    // A person may have started the stage again while this waited for the card.
    let failed = find().filter(|failed| failed.card_id == card_id)?;
    let conn = orchestrator.sink().db().lock().ok()?;
    let now = utc_now_iso();
    link_stage_run_thread(
        &conn,
        &LinkStageRunThreadInput {
            id: &failed.stage_run_id,
            status: "failed",
            thread_id: None,
            workflow_run_id: None,
            worktree_path: None,
            branch: None,
            last_error: failed.reason.as_deref(),
            ended_at: Some(&now),
        },
        &now,
    )
    .ok()?;
    Some(failed.project_id)
}

/// The turn must have ended after the stage started: starting a stage follows an earlier turn.
fn failed_draft(conn: &Connection, thread_id: &str) -> rusqlite::Result<Option<FailedDraft>> {
    conn.query_row(
        "SELECT card.card_id, card.project_id, stage.id,
                (SELECT CASE WHEN json_valid(item.payload_json)
                          THEN json_extract(item.payload_json, '$.failure.message') END
                 FROM orchestration_v2_projection_turn_items item
                 WHERE item.run_id = turn.run_id AND item.type = 'error'
                 ORDER BY item.ordinal DESC LIMIT 1)
         FROM workflow_board_chat_links link
         JOIN workflow_board_cards card ON card.card_id = link.card_id
         JOIN workflow_board_stage_runs stage
           ON stage.card_id = card.card_id AND stage.thread_id = link.thread_id
          AND stage.stage = card.stage
         JOIN orchestration_v2_projection_runs turn ON turn.thread_id = link.thread_id
         WHERE link.thread_id = ?1 AND link.unlinked_at IS NULL
           AND stage.stage IN ('spec', 'plan') AND stage.status = 'running'
           AND stage.workflow_run_id IS NULL
           AND turn.ordinal = (SELECT max(ordinal) FROM orchestration_v2_projection_runs
                               WHERE thread_id = link.thread_id)
           AND turn.status = 'failed'
           AND julianday(turn.completed_at) >= julianday(stage.created_at)
         ORDER BY stage.attempt DESC LIMIT 1",
        [thread_id],
        |row| {
            Ok(FailedDraft {
                card_id: row.get(0)?,
                project_id: row.get(1)?,
                stage_run_id: row.get(2)?,
                reason: row.get(3)?,
            })
        },
    )
    .optional()
}
