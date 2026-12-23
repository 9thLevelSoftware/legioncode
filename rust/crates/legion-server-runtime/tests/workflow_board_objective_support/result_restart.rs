use super::*;
use serde_json::json;

#[tokio::test]
async fn saved_task_result_before_wakeup_cold_restart_advances_once() -> TestResult {
    let (tmp, orch, board, root) = setup_m2_board()?;
    let card = Box::pin(prepare_scope(&board, &orch)).await?;
    std::fs::write(std::path::Path::new(&root).join("first.txt"), "agent edit")?;
    let (stage, workflow) = saved_stage(&orch, card.as_str())?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute("UPDATE orchestration_v2_projection_runs SET status='completed',completed_at='2026-11-29T00:00:00Z' WHERE thread_id IN(SELECT thread_id FROM workflow_board_stage_runs WHERE id=?1)",[&stage])?;
        conn.execute("UPDATE orchestration_v2_effect_outbox SET status='succeeded' WHERE thread_id IN(SELECT thread_id FROM workflow_board_stage_runs WHERE id=?1)",[&stage])?;
        conn.execute_batch("CREATE TEMP TRIGGER fault_before_execute_wakeup BEFORE INSERT ON workflow_signals BEGIN SELECT RAISE(ABORT,'fault after durable task result'); END;")?;
    }
    let completed = board
        .complete_task_from_stage(card.as_str(), &stage, "first", "completed", None)
        .await?;
    assert_eq!(
        completed
            .task_executions
            .iter()
            .filter(|task| task.task_id == "first")
            .count(),
        1
    );
    assert_wait(&orch, &workflow, false)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(
            conn.query_row(
                "SELECT status FROM workflow_board_tasks WHERE card_id=?1 AND task_id='first'",
                [card.as_str()],
                |row| row.get::<_, String>(0)
            )?,
            "completed"
        );
    }
    let saved_result = task_result(&orch, card.as_str())?;
    let revision = completed.summary.revision;
    drop(completed);
    drop(board);
    drop(orch);
    let (orch, board) = workflow_board_m2_support::reopen_m2_board(tmp.path())?;
    assert_eq!(task_result(&orch, card.as_str())?, saved_result);
    Box::pin(assert_recovery_guards(
        &board,
        &orch,
        card.as_str(),
        &stage,
        &workflow,
    ))
    .await?;
    board.process_settled_turns().await;
    assert_wait(&orch, &workflow, true)?;
    board.process_execution_objectives().await;
    let after = board.get_execution_objective("result-restart")?;
    let (stage_count, result_count): (u64, u64) = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.query_row("SELECT (SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id='second'),(SELECT attempt_count FROM workflow_board_tasks WHERE card_id=?1 AND task_id='first')",[card.as_str()],|row|Ok((row.get(0)?,row.get(1)?)))?
    };
    assert_eq!((stage_count, result_count), (1, 1));
    board.process_settled_turns().await;
    board.process_execution_objectives().await;
    assert_eq!(
        board.get_execution_objective("result-restart")?.revision,
        after.revision
    );
    assert_wait(&orch, &workflow, true)?;
    assert_eq!(task_result(&orch, card.as_str())?, saved_result);
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id='second'",
            [card.as_str()],
            |row| row.get::<_, u64>(0)
        )?,
        1
    );
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'",[],|row|row.get::<_,u64>(0))?,2);
    assert!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id=?1",
            [card.as_str()],
            |row| row.get::<_, u64>(0)
        )? >= revision
    );
    Ok(())
}

fn saved_stage(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    Ok(conn.query_row("SELECT id,workflow_run_id FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id='first'",[card],|row|Ok((row.get(0)?,row.get(1)?)))?)
}
fn assert_wait(
    orch: &legion_orchestrator::Orchestrator,
    workflow: &str,
    woken: bool,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM workflow_waits WHERE run_id=?1 AND name='await_execute_completion' AND signalled_at IS NULL AND woke_json IS NULL",[workflow],|row|row.get::<_,u64>(0))?,u64::from(!woken));
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM workflow_signals WHERE signal_id=(SELECT 'exec-'||id FROM workflow_board_stage_runs WHERE workflow_run_id=?1)",[workflow],|row|row.get::<_,u64>(0))?,u64::from(woken));
    if woken {
        assert_eq!(
            conn.query_row(
                "SELECT status FROM workflow_runs WHERE run_id=?1",
                [workflow],
                |row| row.get::<_, String>(0)
            )?,
            "completed"
        );
    }
    Ok(())
}

fn task_result(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    Ok(conn.query_row("SELECT json_array(status,completed_at,last_diff_digest,attempt_count,updated_at,active_stage_run_id) FROM workflow_board_tasks WHERE card_id=?1 AND task_id='first'",[card],|row|row.get(0))?)
}

async fn assert_recovery_guards(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    stage: &str,
    workflow: &str,
) -> TestResult {
    let original: String = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.query_row("SELECT payload_json FROM workflow_engine_journal WHERE run_id=?1 AND entry_key='agent/execute/0/start'",[workflow],|row|row.get(0))?
    };
    let mut unrelated: serde_json::Value = serde_json::from_str(&original)?;
    unrelated["threadId"] = json!("unrelated-thread");
    for payload in [None, Some("{}".to_owned()), Some(unrelated.to_string())] {
        {
            let conn = orch.sink().db().lock().map_err(|_| "lock")?;
            conn.execute("UPDATE workflow_engine_journal SET payload_json=?2 WHERE run_id=?1 AND entry_key='agent/execute/0/start'",rusqlite::params![workflow,payload])?;
        }
        board.process_settled_turns().await;
        assert_wait(orch, workflow, false)?;
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'",[],|row|row.get::<_,u64>(0))?,1);
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute("UPDATE workflow_engine_journal SET payload_json=?2 WHERE run_id=?1 AND entry_key='agent/execute/0/start'",rusqlite::params![workflow,original])?;
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute("UPDATE workflow_board_tasks SET active_stage_run_id=NULL WHERE card_id=?1 AND task_id='first'",[card])?;
    }
    board.process_settled_turns().await;
    assert_wait(orch, workflow, false)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id='second'",[card],|row|row.get::<_,u64>(0))?,0);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'",[],|row|row.get::<_,u64>(0))?,1);
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute("UPDATE workflow_board_tasks SET active_stage_run_id=?2 WHERE card_id=?1 AND task_id='first'",rusqlite::params![card,stage])?;
    }
    Ok(())
}

async fn prepare_scope(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
) -> Result<legion_contracts::ids::WorkflowCardId, Box<dyn std::error::Error>> {
    let (card, _) = Box::pin(setup_approved_m3_card(
        board,
        None,
        vec![
            m3_task("first", vec!["first.txt"], vec![], &[]),
            m3_task("second", vec!["second.txt"], vec![], &["first"]),
        ],
        vec![],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect task"}),
        )?],
    ))
    .await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("restart-owner"),
        )?
    };
    board.authorize_execution_objective(
        &human.subject,
        &human.session_id,
        &AuthorizeExecutionObjectiveInput {
            objective_id: "result-restart".into(),
            project_id: "proj-board-1".into(),
            environment_id: "env-board-test".into(),
            card_ids: vec![card.as_str().into()],
            max_dispatches: 2,
            verification: None,
            review: None,
            reviews: None,
            wait_for_change_acceptance: None,
        },
    )?;
    board.process_execution_objectives().await;
    Ok(card)
}
