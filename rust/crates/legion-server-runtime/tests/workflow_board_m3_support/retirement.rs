use super::{
    m3_support::{m3_task, setup_approved_m3_card},
    workflow_board_m2_support::{TestResult, setup_m2_board},
};
use serde_json::json;

pub(super) async fn prove_retirement_gate() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let input = std::path::Path::new(&root).join("consumer-contract.txt");
    std::fs::write(&input, "Original consumer contract")?;
    let mut tasks = vec![
        m3_task("compatibility", vec!["src/compatibility.txt"], vec![], &[]),
        m3_task(
            "transition",
            vec!["src/transition.txt"],
            vec![],
            &["compatibility"],
        ),
        m3_task(
            "retirement",
            vec!["src/retirement.txt"],
            vec![],
            &["transition"],
        ),
    ];
    tasks[1].verification_commands =
        Some(vec![vec!["git".into(), "rev-parse".into(), "HEAD".into()]]);
    let (card,revision)=Box::pin(setup_approved_m3_card(&board,None,tasks,vec![serde_json::from_value(json!({"id":"compatibility-check","argv":["git","status"]}))?,serde_json::from_value(json!({"id":"transition-check","argv":["git","rev-parse","HEAD"]}))?],vec![serde_json::from_value(json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect consumer compatibility"}))?])).await?;
    let metadata = json!({"compatibilityWindow":"One controlled transition","transitionStep":"Migrate consumers","retirementPrereq":"Current compatibility and transition evidence","compatibilityTaskIds":["compatibility"],"transitionTaskIds":["transition"],"retirementTaskIds":["retirement"],"prerequisiteEvidencePaths":["consumer-contract.txt"],"retirementGate":{"taskChecks":[{"taskId":"compatibility","checkId":"compatibility-check","expectedExitCode":0},{"taskId":"transition","checkId":"transition-check","expectedExitCode":0}],"prerequisiteInputs":[{"path":"consumer-contract.txt","digest":legion_workflows::sha256_prefixed(b"Original consumer contract")}]}});
    let updated=board.update_plan(&serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"strategy":"expand-contract","strategyMetadata":metadata}))?).await?;
    assert_invalid_gates(&board, &card, updated.revision, &metadata).await?;
    let approved = board
        .approve_plan(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            "client",
        )
        .await?;
    Box::pin(prove_observations(
        &orch,
        &board,
        &root,
        &card,
        approved.revision,
    ))
    .await
}

async fn assert_invalid_gates(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    metadata: &serde_json::Value,
) -> TestResult {
    for (path, replacement) in [
        (
            "/retirementGate/taskChecks/1/checkId",
            json!("compatibility-check"),
        ),
        (
            "/retirementGate/taskChecks/0/taskId",
            json!("unrelated-task"),
        ),
        (
            "/retirementGate/prerequisiteInputs/0/path",
            json!("../outside"),
        ),
        (
            "/retirementGate/prerequisiteInputs/0/digest",
            json!("unknown"),
        ),
        ("/retirementTaskIds/0", json!("transition")),
    ] {
        let mut invalid = metadata.clone();
        *invalid
            .pointer_mut(path)
            .ok_or("invalid gate fixture path")? = replacement;
        if let Ok(request) = serde_json::from_value::<
            legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput,
        >(
            json!({"cardId":card,"expectedRevision":revision,"strategyMetadata":invalid}),
        ) {
            assert!(board.update_plan(&request).await.is_err(), "{path}");
        }
    }
    Ok(())
}

async fn prove_observations(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &str,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    let input = std::path::Path::new(root).join("consumer-contract.txt");
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_tasks SET status='completed' WHERE card_id=?1 AND task_id IN ('compatibility','transition')",[card.as_str()])?;
    }
    let failure=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"retirement"}))?).await.expect_err("Task status alone cannot authorize retiring the old interface");
    assert!(failure.message.contains("retirement"), "{failure}");
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_tasks SET status='todo' WHERE card_id=?1 AND task_id IN ('compatibility','transition')",[card.as_str()])?;
    }
    for (task, check) in [
        ("compatibility", "compatibility-check"),
        ("transition", "transition-check"),
    ] {
        let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
        let stage=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":current.summary.revision,"stage":"execute","taskId":task}))?).await?;
        std::fs::create_dir_all(std::path::Path::new(root).join("src"))?;
        std::fs::write(
            std::path::Path::new(root).join(format!("src/{task}.txt")),
            task,
        )?;
        board.run_planned_check(card.as_str(), check, None).await?;
        board
            .complete_task_from_stage(
                card.as_str(),
                stage.stage_run_id.as_str(),
                task,
                "completed",
                None,
            )
            .await?;
    }
    std::fs::write(&input, "Changed consumer contract")?;
    for check in ["compatibility-check", "transition-check"] {
        board.run_planned_check(card.as_str(), check, None).await?;
    }
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let stale=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":current.summary.revision,"stage":"execute","taskId":"retirement"}))?).await.expect_err("Current Check receipts cannot replace the approved consumer contract");
    assert!(stale.message.contains("consumer-contract.txt"), "{stale}");
    std::fs::write(&input, "Original consumer contract")?;
    for check in ["compatibility-check", "transition-check"] {
        board.run_planned_check(card.as_str(), check, None).await?;
    }
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let retired=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":current.summary.revision,"stage":"execute","taskId":"retirement"}))?).await?;
    assert_eq!(retired.task_id.as_deref(), Some("retirement"));
    Ok(())
}
