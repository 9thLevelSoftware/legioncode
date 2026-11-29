use super::{reconcile, record};
use crate::{
    SqliteStore,
    execution_objective_repo::{get_objective, save},
};
use legion_contracts::workflow_board::objective::ExecutionObjective;
use serde_json::json;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn lost_process_owner_blocks_only_its_exact_nonterminal_reserved_attempt() -> Result {
    let store = fixture()?;
    let conn = store.connection();
    reconcile(conn, "objective", "new-epoch")?;
    let objective = get_objective(conn, "objective")?;
    assert_eq!(
        objective.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Blocked
    );
    assert!(
        objective
            .blocker
            .as_deref()
            .is_some_and(|reason| reason.contains("uncertain"))
    );
    assert_eq!(objective.revision, 2);
    assert_eq!(
        conn.query_row(
            "SELECT state FROM workflow_objective_dispatches",
            [],
            |row| row.get::<_, String>(0)
        )?,
        "reserved"
    );
    assert_eq!(
        conn.query_row("SELECT status FROM workflow_board_stage_runs", [], |row| {
            row.get::<_, String>(0)
        })?,
        "running"
    );
    Ok(())
}

#[test]
fn current_legacy_terminal_and_unrelated_attempts_are_not_downgraded() -> Result {
    for mutation in [
        "",
        "UPDATE workflow_execution_objectives SET snapshot_json=json_remove(snapshot_json,'$.processOwners')",
        "UPDATE workflow_board_stage_runs SET thread_id='other'",
        "UPDATE workflow_board_stage_runs SET workflow_run_id='other'",
        "UPDATE workflow_board_stage_runs SET id='other'",
        "UPDATE workflow_board_stage_runs SET status='completed'",
        "UPDATE orchestration_v2_projection_runs SET status='completed'",
        "UPDATE orchestration_v2_projection_runs SET thread_id='other'",
        "UPDATE orchestration_v2_projection_runs SET run_id='other'",
        "UPDATE workflow_objective_dispatches SET state='completed'",
    ] {
        let store = fixture()?;
        let conn = store.connection();
        conn.execute_batch(mutation)?;
        reconcile(
            conn,
            "objective",
            if mutation.is_empty() {
                "original-epoch"
            } else {
                "new-epoch"
            },
        )?;
        let objective = get_objective(conn, "objective")?;
        assert_eq!(
            objective.status,
            legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Running,
            "{mutation}"
        );
        assert_eq!(objective.revision, 1, "{mutation}");
    }
    Ok(())
}

fn fixture() -> Result<SqliteStore> {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    conn.execute_batch(r#"
        INSERT INTO orchestration_v2_projection_threads(thread_id,project_id,title,default_provider,runtime_mode,interaction_mode,created_at,updated_at,payload_json) VALUES('thread','project','Thread','local','auto','default','fixture','fixture','{"workflowRun":{"runId":"workflow","workflow":"execute","environmentId":"environment"}}');
        INSERT INTO workflow_runs(run_id,workflow,version,engine_tag,idempotency_key,title,status,started_at,updated_at) VALUES('workflow','execute',1,'fixture','objective:key','Workflow','running','fixture','fixture');
        INSERT INTO workflow_steps(run_id,name,kind,status,thread_id,started_at) VALUES('workflow','turn','agent','running','thread','fixture');
        INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Card','execute','active','fixture','fixture');
        INSERT INTO workflow_board_stage_runs(id,card_id,stage,task_id,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,thread_id,workflow_run_id,created_at,updated_at)
          VALUES('stage','card','execute','task','objective:key','running',2,'local','local','auto','default','thread','workflow','fixture','fixture');
        INSERT INTO orchestration_v2_projection_runs(run_id,thread_id,ordinal,provider,status,requested_at,payload_json)
          VALUES('provider-run','thread',1,'claudeAgent','running','fixture','{}');
    "#)?;
    let objective: ExecutionObjective = serde_json::from_value(
        json!({"objectiveId":"objective","projectId":"project","environmentId":"environment","baselineId":null,"actor":"Owner","sessionId":"human-session","tasks":[],"maxDispatches":1,"checkoutBindings":{},"revision":1,"status":"running","blocker":null,"processOwners":{"objective:key":{"epoch":"original-epoch","stageRunId":"stage","threadId":"thread","workflowRunId":"workflow","providerRunId":"provider-run"}}}),
    )?;
    save(conn, &objective)?;
    conn.execute_batch("INSERT INTO workflow_objective_dispatches(objective_id,sequence,card_id,task_id,stable_launch_key,state) VALUES('objective',1,'card','task','objective:key','reserved');")?;
    Ok(store)
}

#[test]
fn another_process_never_reissues_recorded_attempt_even_after_objective_cancellation() -> Result {
    for status in ["running", "cancelled"] {
        let store = fixture()?;
        let conn = store.connection();
        let mut objective = get_objective(conn, "objective")?;
        if status == "cancelled" {
            objective.status =
                legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Cancelled;
            save(conn, &objective)?;
        }
        assert!(record(conn, "new-epoch", "thread", "provider-run").is_err());
        assert!(record(conn, "original-epoch", "thread", "second-provider-run").is_err());
        assert!(record(conn, "new-epoch", "thread", "second-provider-run").is_err());
        record(conn, "original-epoch", "thread", "provider-run")?;
        assert_eq!(get_objective(conn, "objective")?, objective);
    }
    Ok(())
}

#[test]
fn atomic_thread_origin_binds_before_workflow_step_thread_is_written() -> Result {
    let store = fixture()?;
    let conn = store.connection();
    conn.execute_batch("UPDATE workflow_steps SET thread_id=NULL; UPDATE workflow_execution_objectives SET snapshot_json=json_remove(snapshot_json,'$.processOwners');")?;
    record(conn, "new-epoch", "thread", "provider-run")?;
    let objective = get_objective(conn, "objective")?;
    assert_eq!(
        objective.process_owners["objective:key"].provider_run_id,
        "provider-run"
    );
    assert_eq!(objective.process_owners["objective:key"].epoch, "new-epoch");
    for mutation in [
        "UPDATE orchestration_v2_projection_threads SET project_id='unrelated'",
        "UPDATE orchestration_v2_projection_threads SET payload_json=json_set(payload_json,'$.workflowRun.environmentId','unrelated')",
        "UPDATE orchestration_v2_projection_threads SET payload_json=json_set(payload_json,'$.workflowRun.workflow','unrelated')",
    ] {
        let store = fixture()?;
        let conn = store.connection();
        conn.execute_batch(mutation)?;
        assert!(
            record(conn, "new-epoch", "thread", "provider-run").is_err(),
            "{mutation}"
        );
    }
    Ok(())
}

#[test]
fn terminal_prior_turn_allows_exact_followup_without_losing_provider_history() -> Result {
    for mutation in [
        "",
        "UPDATE orchestration_v2_projection_runs SET status='running',completed_at=NULL WHERE run_id='provider-run'",
        "UPDATE orchestration_v2_projection_runs SET status='unknown' WHERE run_id='provider-run'",
        "DELETE FROM orchestration_v2_projection_runs WHERE run_id='provider-run'",
        "UPDATE orchestration_v2_projection_runs SET thread_id='other' WHERE run_id='provider-run'",
        "UPDATE orchestration_v2_projection_runs SET completed_at=NULL WHERE run_id='provider-run'",
        "UPDATE orchestration_v2_projection_runs SET thread_id='other' WHERE run_id='followup-run'",
    ] {
        let store = fixture()?;
        let conn = store.connection();
        conn.execute_batch("UPDATE orchestration_v2_projection_runs SET status='completed',completed_at='fixture'; INSERT INTO orchestration_v2_projection_runs(run_id,thread_id,ordinal,provider,status,requested_at,payload_json) VALUES('followup-run','thread',2,'claudeAgent','starting','fixture','{}');")?;
        conn.execute_batch(mutation)?;
        let result = record(conn, "new-epoch", "thread", "followup-run");
        let owner = get_objective(conn, "objective")?.process_owners["objective:key"].clone();
        if mutation.is_empty() {
            result?;
            assert_eq!(owner.provider_run_id, "followup-run");
            assert_eq!(owner.epoch, "new-epoch");
            assert_eq!(
                conn.query_row(
                    "SELECT COUNT(*) FROM orchestration_v2_projection_runs",
                    [],
                    |row| row.get::<_, u64>(0)
                )?,
                2
            );
        } else {
            assert!(result.is_err(), "{mutation}");
            assert_eq!(owner.provider_run_id, "provider-run");
        }
    }
    Ok(())
}
