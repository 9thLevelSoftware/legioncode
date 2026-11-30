use super::{TestResult, replay_model, setup_m2_board};
use legion_contracts::{
    ids::{
        NodeId, ProviderDriverKind, ProviderSessionId, ProviderThreadId, ProviderTurnId,
        RunAttemptId,
    },
    orchestration::{Run, RunAttempt, RunStatus},
};
use legion_server_runtime::turn_events::{TurnEmitContext, commit_runtime_events};
use rusqlite::params;
use serde_json::{Value, json};

pub(super) async fn prove_later_attempts() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let card=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Later native attempt usage","brief":"Attribute exact provider frames","modelSelection":replay_model(),"runtimeMode":"full-access","interactionMode":"default"}))?)?;
    let stage=board.start_stage(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"stage":"spec"}))?).await?;
    let worker = orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions::default(),
    );
    worker.drain().await?;
    let mut run: Run = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let raw:String=conn.query_row("SELECT r.payload_json FROM workflow_steps s JOIN orchestration_v2_projection_runs r ON r.run_id=s.turn_id WHERE s.run_id=?1 AND s.name='spec'",[stage.run_id.as_ref().ok_or("workflow")?.as_str()],|row|row.get(0))?;
        serde_json::from_str(&raw)?
    };
    emit_native_attempt(&orch, &mut run, false)?;
    let input =
        serde_json::from_value(json!({"cardId":card.summary.card_id,"projectId":"proj-board-1"}))?;
    let read = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::to_value(board.get_card_detail(&input)?)?["stageUsage"]["rows"][0].clone())
    };
    let ambiguous = read()?;
    assert_eq!(ambiguous["laterAttempts"]["rows"][0]["status"], "unknown");
    assert!(
        ambiguous["laterAttempts"]["rows"][0]
            .get("inputTokens")
            .is_none()
    );
    let turn = emit_native_attempt(&orch, &mut run, true)?;
    let measured = read()?;
    assert!(
        measured.get("inputTokens").is_none(),
        "Later counts do not become initial-attempt totals"
    );
    assert_eq!(
        measured["laterAttempts"]["rows"],
        json!([{"attemptOrdinal":2,"runAttemptId":"known-attempt-2","providerTurnId":turn,"status":"complete","inputTokens":31,"outputTokens":0,"hasSubagents":false}])
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute("UPDATE orchestration_v2_projection_provider_turns SET thread_id='foreign-thread' WHERE provider_turn_id=?1",[&turn])?;
    }
    let foreign = read()?;
    assert_eq!(foreign["laterAttempts"]["rows"][0]["status"], "unknown");
    assert!(
        foreign["laterAttempts"]["rows"][0]
            .get("inputTokens")
            .is_none()
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute("UPDATE orchestration_v2_projection_provider_turns SET thread_id=?2 WHERE provider_turn_id=?1",params![turn,stage.thread_id.as_str()])?;
        conn.execute("UPDATE orchestration_v2_projection_nodes SET parent_node_id='subagent-parent' WHERE node_id='known-root-2'",[])?;
    }
    assert_eq!(read()?["laterAttempts"]["rows"][0]["status"], "unknown");
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    conn.execute("UPDATE orchestration_v2_projection_nodes SET parent_node_id=NULL WHERE node_id='known-root-2'",[])?;
    seed_unrelated_and_missing(&conn, &run, stage.thread_id.as_str())?;
    drop(conn);
    let bounded = read()?;
    let rows = bounded["laterAttempts"]["rows"].as_array().ok_or("rows")?;
    assert_eq!(rows.len(), 4);
    assert_eq!(bounded["laterAttempts"]["truncated"], true);
    assert_eq!(rows[0]["attemptOrdinal"], 4);
    assert_eq!(rows[3]["attemptOrdinal"], 7);
    assert!(rows.iter().all(|row| row["status"] == "unknown"
        && row.get("inputTokens").is_none()
        && row.get("outputTokens").is_none()));
    assert!(
        !rows
            .iter()
            .any(|row| row["providerTurnId"] == "unrelated-turn")
    );
    Ok(())
}

fn emit_native_attempt(
    orch: &legion_orchestrator::Orchestrator,
    run: &mut Run,
    distinct_turn: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    run.active_attempt_id = Some(RunAttemptId::new("known-attempt-2")?);
    run.root_node_id = Some(NodeId::new("known-root-2")?);
    let attempt = RunAttempt {
        id: run.active_attempt_id.clone().ok_or("attempt")?,
        native_thread_id: None,
        run_id: run.id.clone(),
        attempt_ordinal: 2,
        root_node_id: run.root_node_id.clone().ok_or("root")?,
        provider_instance_id: run.provider_instance_id.clone(),
        provider_thread_id: ProviderThreadId::new("known-provider-thread-2")?,
        provider_turn_id: None,
        reason: "controlled known later attempt fixture".into(),
        status: "running".into(),
        started_at: None,
        completed_at: None,
    };
    let now = "2026-11-29T12:00:00Z";
    let mut context = TurnEmitContext::new(
        run,
        ProviderDriverKind::new("devReplay")?,
        ProviderSessionId::new("known-session-2")?,
        attempt.provider_thread_id.clone(),
        now.into(),
        1,
    )?;
    if distinct_turn {
        context.provider_turn_id = ProviderTurnId::new("known-provider-turn-2")?;
    }
    commit_runtime_events(
        orch.sink(),
        &run.thread_id,
        "usage-attempt-start",
        now,
        context.build_start_events(run, Some(&attempt), now)?,
        vec![],
    )?;
    context.turn_token_usage = Some(
        json!({"usageScope":"main_agent","usageStatus":"complete","inputTokens":31,"outputTokens":0,"cachedInputTokens":0,"hasSubagents":false}),
    );
    commit_runtime_events(
        orch.sink(),
        &run.thread_id,
        "usage-attempt-finish",
        now,
        context.build_finish_events(run, Some(&attempt), RunStatus::Completed, now)?,
        vec![],
    )?;
    Ok(context.provider_turn_id.to_string())
}

fn seed_unrelated_and_missing(conn: &rusqlite::Connection, run: &Run, thread: &str) -> TestResult {
    conn.execute("INSERT INTO orchestration_v2_projection_runs(run_id,thread_id,ordinal,provider,status,requested_at,payload_json,provider_instance_id) VALUES('unrelated-run',?1,2,'devReplay','completed','now','{}','devReplay')",[thread])?;
    for ordinal in 3..8 {
        conn.execute("INSERT INTO orchestration_v2_projection_run_attempts(attempt_id,thread_id,run_id,attempt_ordinal,root_node_id,provider,provider_instance_id,provider_thread_id,status,payload_json) VALUES(?1,?2,?3,?4,?1,'devReplay','devReplay',?1,'completed','{}')",params![format!("missing-{ordinal}"),thread,run.id.as_str(),ordinal])?;
    }
    conn.execute("INSERT INTO orchestration_v2_projection_run_attempts(attempt_id,thread_id,run_id,attempt_ordinal,root_node_id,provider,provider_instance_id,provider_thread_id,provider_turn_id,status,payload_json) VALUES('unrelated-attempt',?1,'unrelated-run',2,'unrelated-node','devReplay','devReplay','unrelated-provider-thread','unrelated-turn','completed','{}')",[thread])?;
    conn.execute("INSERT INTO orchestration_v2_projection_provider_turns(provider_turn_id,thread_id,provider_thread_id,node_id,run_attempt_id,ordinal,status,payload_json) VALUES('unrelated-turn',?1,'unrelated-provider-thread','unrelated-node','unrelated-attempt',1,'completed',?2)",params![thread,json!({"turnTokenUsage":{"usageScope":"main_agent","usageStatus":"complete","inputTokens":9000,"outputTokens":8000,"cachedInputTokens":0,"hasSubagents":false}}).to_string()])?;
    Ok(())
}
