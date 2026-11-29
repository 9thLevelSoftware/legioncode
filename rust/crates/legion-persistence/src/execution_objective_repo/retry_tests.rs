use super::retire_retried_terminal_attempt;
use crate::SqliteStore;
use legion_contracts::workflow_board::objective::ObjectiveDispatch;
use rusqlite::Connection;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn terminal_retry_retirement_preserves_history_and_consumes_budget() -> Result {
    let (store, dispatch) = fixture()?;
    let conn = store.connection();
    assert!(retire_retried_terminal_attempt(conn, &dispatch)?);
    assert_eq!(state(conn)?, "failed");
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_objective_dispatches",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        1
    );
    assert_eq!(
        conn.query_row(
            "SELECT id FROM workflow_board_stage_runs WHERE stable_launch_key='objective:key'",
            [],
            |row| row.get::<_, String>(0)
        )?,
        "stage"
    );
    assert_eq!(
        conn.query_row(
            "SELECT run_id FROM orchestration_v2_projection_runs",
            [],
            |row| row.get::<_, String>(0)
        )?,
        "provider-run"
    );
    Ok(())
}

#[test]
fn unproven_retry_or_active_unknown_effects_never_retire_the_old_reservation() -> Result {
    for mutation in [
        "DELETE FROM workflow_board_revisions",
        "UPDATE workflow_board_revisions SET payload_json='{\"stepKind\":\"task\",\"targetId\":\"other\"}'",
        "UPDATE workflow_board_revisions SET revision=1",
        "UPDATE workflow_board_revisions SET actor_kind='thread'",
        "UPDATE workflow_board_tasks SET status='blocked'",
        "UPDATE workflow_board_tasks SET active_stage_run_id='stage'",
        "UPDATE workflow_board_stage_runs SET status='running'",
        "UPDATE workflow_board_stage_runs SET ended_at=NULL",
        "UPDATE orchestration_v2_thread_launch_workflows SET status='preparing'",
        "UPDATE orchestration_v2_thread_launch_workflows SET message_committed=0",
        "UPDATE orchestration_v2_thread_launch_workflows SET thread_id='unbound-thread'",
        "UPDATE orchestration_v2_projection_runs SET status='running'",
        "UPDATE orchestration_v2_projection_runs SET status='unknown'",
        "DELETE FROM orchestration_v2_projection_runs",
        "UPDATE orchestration_v2_effect_outbox SET status='pending'",
        "UPDATE orchestration_v2_effect_outbox SET status='running'",
        "DELETE FROM orchestration_v2_effect_outbox",
    ] {
        let (store, dispatch) = fixture()?;
        let conn = store.connection();
        conn.execute_batch(mutation)?;
        assert!(
            !retire_retried_terminal_attempt(conn, &dispatch)?,
            "{mutation}"
        );
        assert_eq!(state(conn)?, "reserved", "{mutation}");
    }
    Ok(())
}

fn state(conn: &Connection) -> Result<String> {
    Ok(conn.query_row(
        "SELECT state FROM workflow_objective_dispatches",
        [],
        |row| row.get(0),
    )?)
}
fn fixture() -> Result<(SqliteStore, ObjectiveDispatch)> {
    let store = SqliteStore::open_in_memory()?;
    store.connection().execute_batch(r#"
        INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Card','execute','active','fixture','fixture');
        INSERT INTO workflow_board_tasks(card_id,task_id,title,status,created_at,updated_at) VALUES('card','task','Task','todo','fixture','fixture');
        INSERT INTO workflow_board_stage_runs(id,card_id,stage,task_id,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,thread_id,created_at,updated_at,ended_at)
          VALUES('stage','card','execute','task','objective:key','failed',2,'devReplay','dev-replay','auto','default','thread','fixture','fixture','fixture');
        INSERT INTO workflow_board_revisions(id,card_id,revision,stage,kind,actor_kind,payload_json,created_at)
          VALUES('retry','card',4,'execute','step_retried','client','{"stepKind":"task","targetId":"task"}','fixture');
        INSERT INTO orchestration_v2_thread_launch_workflows(command_id,thread_id,project_id,status,title,setup_committed,thread_committed,message_committed,created_at,updated_at)
          VALUES('objective:key','thread','project','committed','Launch',1,1,1,'fixture','fixture');
        INSERT INTO orchestration_v2_projection_runs(run_id,thread_id,ordinal,provider,status,requested_at,completed_at,payload_json)
          VALUES('provider-run','thread',1,'devReplay','completed','fixture','fixture','{}');
        INSERT INTO orchestration_v2_effect_outbox(effect_id,command_id,thread_id,effect_type,payload_json,status,available_at,created_at,updated_at)
          VALUES('start','command','thread','provider-turn.start','{}','succeeded','fixture','fixture','fixture');
        INSERT INTO workflow_execution_objectives(objective_id,project_id,status,snapshot_json) VALUES('objective','project','blocked','{}');
        INSERT INTO workflow_objective_dispatches(objective_id,sequence,card_id,task_id,stable_launch_key,state) VALUES('objective',1,'card','task','objective:key','reserved');
    "#)?;
    Ok((
        store,
        ObjectiveDispatch {
            objective_id: "objective".into(),
            sequence: 1,
            card_id: "card".into(),
            task_id: "task".into(),
            expected_revision: 4,
            stable_launch_key: "objective:key".into(),
        },
    ))
}
