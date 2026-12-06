#[path = "workflow_board_m2_support/mod.rs"]
mod support;

use rusqlite::params;
use serde_json::{Value, json};
use support::{TestResult, replay_model, setup_m2_board};
#[path = "workflow_board_usage_support/later.rs"]
mod later;

#[tokio::test]
async fn usage_itemizes_exact_later_native_attempts_without_unrelated_turns_or_unknown_zeroes()
-> TestResult {
    Box::pin(later::prove_later_attempts()).await
}

#[tokio::test]
async fn stage_usage_can_bind_a_native_root_turn_without_an_attempt_record() -> TestResult {
    use legion_orchestrator::outbox::OutboxWorkerOptions;
    use legion_server_runtime::RuntimeOutboxExecutor;
    use std::sync::Arc;

    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let card = board.create_card(&serde_json::from_value(json!({
        "projectId":"proj-board-1","title":"Native usage proof","brief":"Plan an accounting demonstration",
        "sourceType":"idea","modelSelection":replay_model(),"runtimeMode":"full-access","interactionMode":"default"
    }))?)?;
    let stage = board
        .start_stage(&serde_json::from_value(json!({
            "cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"stage":"spec"
        }))?)
        .await?;
    let worker = orchestrator.manual_outbox_worker(
        RuntimeOutboxExecutor::new(Arc::clone(&orchestrator)),
        OutboxWorkerOptions::default(),
    );
    worker.drain().await?;
    let input =
        serde_json::from_value(json!({"cardId":card.summary.card_id,"projectId":"proj-board-1"}))?;
    let read = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::to_value(board.get_card_detail(&input)?)?["stageUsage"]["rows"][0].clone())
    };
    let provider_turn = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        let id: String = conn.query_row(
            "SELECT provider_turn_id FROM orchestration_v2_projection_provider_turns
             WHERE thread_id=?1 AND run_attempt_id IS NULL AND status='completed'",
            [stage.thread_id.as_str()],
            |row| row.get(0),
        )?;
        conn.execute(
            "UPDATE orchestration_v2_projection_provider_turns
             SET payload_json=json_set(payload_json,'$.turnTokenUsage',json(?2)) WHERE provider_turn_id=?1",
            params![id, json!({"usageScope":"main_agent","usageStatus":"complete","inputTokens":92,"outputTokens":15,"hasSubagents":false}).to_string()],
        )?;
        id
    };
    let observed = read()?;
    assert_eq!(observed["providerTurnId"], provider_turn);
    assert!(observed.get("runAttemptId").is_none());
    assert_eq!(observed["status"], "partial");
    assert_eq!(observed["inputTokens"], 92);
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        assert_eq!(
            conn.execute(
                "UPDATE orchestration_v2_effect_outbox SET attempt_count=2
             WHERE thread_id=?1 AND effect_type='provider-turn.start'",
                [stage.thread_id.as_str()],
            )?,
            1
        );
    }
    let uncertain = read()?;
    assert_eq!(uncertain["status"], "unknown");
    assert!(uncertain.get("providerTurnId").is_none());
    Ok(())
}

#[tokio::test]
async fn stage_usage_reports_only_its_bound_initial_main_agent_turn() -> TestResult {
    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let card = board.create_card(&serde_json::from_value(json!({
        "projectId":"proj-board-1","title":"Usage proof","brief":"Plan an accounting demonstration",
        "sourceType":"idea","modelSelection":replay_model(),"runtimeMode":"full-access","interactionMode":"default"
    }))?)?;
    let stage = board
        .start_stage(&serde_json::from_value(json!({
            "cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"stage":"spec"
        }))?)
        .await?;
    let input =
        serde_json::from_value(json!({"cardId":card.summary.card_id,"projectId":"proj-board-1"}))?;
    let read = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::to_value(board.get_card_detail(&input)?)?["stageUsage"]["rows"][0].clone())
    };
    let initial = read()?;
    assert_eq!(initial["stageRunId"], stage.stage_run_id.as_str());
    assert_eq!(initial["status"], "unknown");
    let native_run = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        let native_run: String = conn.query_row(
            "SELECT turn_id FROM workflow_steps WHERE run_id=?1 AND name='spec'",
            [stage.run_id.as_ref().ok_or("workflow run")?.as_str()],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO orchestration_v2_projection_run_attempts(attempt_id,thread_id,run_id,attempt_ordinal,root_node_id,
                 provider,provider_instance_id,provider_thread_id,provider_turn_id,status,payload_json)
             VALUES('first-attempt',?1,?2,1,'root','devReplay','devReplay','native-thread','main-turn','completed','{}')",
            params![stage.thread_id.as_str(), native_run],
        )?;
        let unrelated = json!({"turnTokenUsage":{"usageScope":"main_agent","usageStatus":"complete","hasSubagents":false,
            "inputTokens":9000,"outputTokens":8000}});
        conn.execute(
            "INSERT INTO orchestration_v2_projection_provider_turns(provider_turn_id,thread_id,provider_thread_id,node_id,
                 run_attempt_id,ordinal,status,payload_json)
             VALUES('main-turn',?1,'native-thread','root','first-attempt',1,'completed','{}'),
                   ('other-turn',?1,'native-thread','subagent','first-attempt',2,'completed',?2)",
            params![stage.thread_id.as_str(), unrelated.to_string()],
        )?;
        native_run
    };
    let unknown = read()?;
    assert_eq!(unknown["providerTurnId"], "main-turn");
    assert_eq!(unknown["status"], "unknown");
    assert!(unknown.get("inputTokens").is_none());

    let put_usage = |usage: Value| -> TestResult {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE orchestration_v2_projection_provider_turns SET payload_json=?1 WHERE provider_turn_id='main-turn'",
            [json!({"turnTokenUsage":usage}).to_string()])?;
        Ok(())
    };
    put_usage(
        json!({"usageScope":"main_agent","usageStatus":"complete","hasSubagents":true,
        "inputTokens":110,"outputTokens":45,"cachedInputTokens":23,"otherUsage":{"inputTokens":9000,"outputTokens":8000}}),
    )?;
    let complete = read()?;
    assert_eq!(
        complete,
        json!({"stageRunId":stage.stage_run_id,"scope":"initialProviderAttemptMainAgent",
        "status":"complete","orchestrationRunId":native_run,"runAttemptId":"first-attempt","providerTurnId":"main-turn",
        "inputTokens":110,"outputTokens":45,"hasSubagents":true})
    );
    put_usage(
        json!({"usageScope":"main_agent","usageStatus":"complete","hasSubagents":false,
        "inputTokens":120,"outputTokens":0}),
    )?;
    let synthetic = read()?;
    assert_eq!(synthetic["status"], "partial");
    assert_eq!(synthetic["inputTokens"], 120);
    assert!(synthetic.get("outputTokens").is_none());
    assert!(synthetic.get("hasSubagents").is_none());
    put_usage(
        json!({"usageScope":"main_agent","usageStatus":"complete","hasSubagents":false,
        "inputTokens":120,"outputTokens":14}),
    )?;
    let incremental = read()?;
    assert_eq!(incremental["status"], "partial");
    assert_eq!(incremental["outputTokens"], 14);
    put_usage(json!({"usageScope":"main_agent","usageStatus":"partial","inputTokens":12}))?;
    let partial = read()?;
    assert_eq!(partial["status"], "partial");
    assert_eq!(partial["inputTokens"], 12);
    assert!(partial.get("outputTokens").is_none());
    put_usage(
        json!({"usageScope":"main_agent","usageStatus":"complete","localCommand":true,
        "inputTokens":500,"outputTokens":200}),
    )?;
    assert_eq!(read()?["status"], "unknown");
    Ok(())
}
