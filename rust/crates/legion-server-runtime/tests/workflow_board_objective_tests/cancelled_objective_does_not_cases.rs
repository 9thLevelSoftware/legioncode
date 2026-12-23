use super::*;

#[tokio::test]
async fn cancelled_objective_does_not_release_a_running_project_attempt() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let mut cards = Vec::new();
    for id in ["TSK-A", "TSK-B"] {
        let (card,_)=Box::pin(setup_approved_m3_card(&board,None,vec![m3_task(id,vec!["src/work.txt"],vec![],&[])],vec![],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}))?])).await?;
        cards.push(card.as_str().to_owned());
    }
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput {
                subject: Some("objective-human".into()),
                scopes: vec!["orchestration:operate".into()],
                ..IssueSessionInput::default()
            },
        )?
    };
    let input = |id: &str, card: String| AuthorizeExecutionObjectiveInput {
        objective_id: id.into(),
        project_id: "proj-board-1".into(),
        environment_id: "env-board-test".into(),
        card_ids: vec![card],
        max_dispatches: 1,
        verification: None,
        review: None,
        reviews: None,
        wait_for_change_acceptance: None,
    };
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &input("first", cards[0].clone()),
    )?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[0], 1)?;
    let denied = board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await
        .expect_err("manual cannot bypass running objective");
    assert!(denied.message.contains("owns this project"));
    let current = board.get_execution_objective("first")?;
    board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "first",
            current.revision,
            ExecutionObjectiveStatus::Cancelled,
        )
        .await?;
    let denied = board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await
        .expect_err("cancelling scheduling does not release active writer");
    assert!(denied.message.contains("active or uncertain"));
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &input("second", cards[1].clone()),
    )?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[1], 0)?;
    assert!(
        board
            .get_execution_objective("second")?
            .blocker
            .ok_or("blocker")?
            .contains("active or uncertain")
    );
    settle_fixture(&orch, &cards[0])?;
    let second = board.get_execution_objective("second")?;
    board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "second",
            second.revision,
            ExecutionObjectiveStatus::Cancelled,
        )
        .await?;
    board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await?;
    assert_started(&orch, &cards[1], 1)?;
    Ok(())
}

#[tokio::test]
async fn objective_blocks_exhausted_budget_and_changed_launch_authority() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let mut cards = Vec::new();
    for id in ["TSK-A", "TSK-B"] {
        let (card,_)=Box::pin(setup_approved_m3_card(&board,None,vec![m3_task(id,vec!["src/work.txt"],vec![],&[])],vec![],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}))?])).await?;
        cards.push(card.as_str().to_owned());
    }
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput {
                subject: Some("objective-human".into()),
                scopes: vec!["orchestration:operate".into()],
                ..IssueSessionInput::default()
            },
        )?
    };
    let input = budget_objective_input;
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &input("budget", cards.clone()),
    )?;
    board.process_execution_objectives().await;
    settle_fixture(&orch, &cards[0])?;
    board.process_execution_objectives().await;
    let budget = board.get_execution_objective("budget")?;
    assert!(budget.blocker.ok_or("budget blocker")?.contains("limit"));
    assert_started(&orch, &cards[1], 0)?;
    board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "budget",
            budget.revision,
            ExecutionObjectiveStatus::Cancelled,
        )
        .await?;
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &input("config", vec![cards[1].clone()]),
    )?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET runtime_mode='read-only' WHERE card_id=?1",
            [&cards[1]],
        )?;
    }
    board.process_execution_objectives().await;
    let config = board.get_execution_objective("config")?;
    assert!(config.blocker.ok_or("config blocker")?.contains("runtime"));
    assert_started(&orch, &cards[1], 0)?;
    board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "config",
            config.revision,
            ExecutionObjectiveStatus::Cancelled,
        )
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET runtime_mode='full-access' WHERE card_id=?1",
            [&cards[1]],
        )?;
    }
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &input("approval", vec![cards[1].clone()]),
    )?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE workflow_board_approvals SET status='stale' WHERE card_id=?1 AND gate='plan'",
            [&cards[1]],
        )?;
    }
    board.process_execution_objectives().await;
    assert!(
        board
            .get_execution_objective("approval")?
            .blocker
            .ok_or("approval blocker")?
            .contains("Plan approval")
    );
    assert_started(&orch, &cards[1], 0)?;
    Ok(())
}

#[tokio::test]
async fn startup_observer_dispatches_previously_reserved_objective() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-STARTUP", vec!["src/work.txt"], vec![], &[])],
        vec![],
        vec![serde_json::from_value(
            serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    let now = 1_800_000_000_000;
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        issue_scoped_session_at(
            &conn,
            IssueSessionInput {
                subject: Some("objective-human".into()),
                scopes: vec!["orchestration:operate".into()],
                ..IssueSessionInput::default()
            },
            now,
        )?
    };
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &AuthorizeExecutionObjectiveInput {
            objective_id: "startup".into(),
            project_id: "proj-board-1".into(),
            environment_id: "env-board-test".into(),
            card_ids: vec![card.as_str().into()],
            max_dispatches: 1,
            verification: None,
            review: None,
            reviews: None,
            wait_for_change_acceptance: None,
        },
    )?;
    let reserved = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        prepare_dispatch(&conn, "startup", "env-board-test", now)?.ok_or("reserved")?
    };
    let mut public_claim = manual_input(&orch, card.as_str(), "TSK-STARTUP")?;
    public_claim.stable_launch_key = Some(reserved.stable_launch_key.clone());
    public_claim.model_selection = Some(serde_json::from_value(
        serde_json::json!({"instanceId":"override","model":"override-model"}),
    )?);
    public_claim.runtime_mode = Some(legion_contracts::policy::RuntimeMode::FullAccess);
    let denied = board
        .start_stage(&public_claim)
        .await
        .expect_err("public launch cannot consume objective authority with overrides");
    assert!(denied.message.contains("reserved"));
    assert_started(&orch, card.as_str(), 0)?;
    let mut changes = board.subscribe_changes();
    let observer = board.spawn_turn_observer();
    changes.recv().await?;
    observer.abort();
    observer.await.expect_err("observer cancelled");
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let (count,key):(i64,String)=conn.query_row("SELECT COUNT(*),stable_launch_key FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute'",[card.as_str()],|r|Ok((r.get(0)?,r.get(1)?)))?;
    assert_eq!(count, 1);
    assert_eq!(key, reserved.stable_launch_key);
    let (status, thread): (String, Option<String>) = conn.query_row(
        "SELECT status,thread_id FROM workflow_board_stage_runs WHERE stable_launch_key=?1",
        [key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(status, "running");
    assert!(thread.is_some());
    Ok(())
}

#[tokio::test]
async fn manual_execute_admission_blocks_shared_checkout_until_settlement() -> TestResult {
    let (tmp, orch, board, root) = setup_m2_board()?;
    let mut cards = Vec::new();
    for id in ["TSK-A", "TSK-B", "TSK-C"] {
        let check = serde_json::from_value(
            serde_json::json!({"id":"CHK-ADMISSION","argv":["git","--version"]}),
        )?;
        let (card,_)=Box::pin(setup_approved_m3_card(&board,None,vec![m3_task(id,vec!["src/work.txt"],vec![],&[])],vec![check],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}))?])).await?;
        cards.push(card.as_str().to_owned());
    }
    let a = manual_input(&orch, &cards[0], "TSK-A")?;
    let b = manual_input(&orch, &cards[1], "TSK-B")?;
    move_card_to_project_alias(&orch, &cards[1])?;
    let first = board.start_stage(&a).await?;
    assert_manual_check_admission(&board, &cards[0], &cards[1]).await?;
    let denied = board
        .start_stage(&b)
        .await
        .expect_err("same checkout still has an Execute writer");
    assert_eq!(
        denied.code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert!(denied.message.contains("checkout"), "{}", denied.message);
    assert_started(&orch, &cards[0], 1)?;
    assert_started(&orch, &cards[1], 0)?;
    let worktree = tmp.path().join("independent-checkout");
    add_detached_worktree(&root, &worktree)?;
    let mut independent = manual_input(&orch, &cards[2], "TSK-C")?;
    independent.workspace_strategy = Some(
        legion_contracts::orchestration::WorkspaceStrategy::ExistingWorktree {
            worktree_path: worktree.to_string_lossy().into_owned(),
            branch: None,
        },
    );
    board.start_stage(&independent).await?;
    assert_started(&orch, &cards[2], 1)?;
    let source = std::path::Path::new(&root).join("src");
    std::fs::create_dir_all(&source)?;
    std::fs::write(source.join("work.txt"), "agent edit")?;
    let settled = board
        .complete_task_from_stage(
            &cards[0],
            first.stage_run_id.as_str(),
            "TSK-A",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        settled.task_executions[0].status,
        legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed
    );
    let queued = board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await
        .expect_err("stage completion must not release a queued provider writer");
    assert!(queued.message.contains("checkout"), "{}", queued.message);
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(
            conn.execute(
                "UPDATE orchestration_v2_projection_runs SET status='completed'
                 WHERE thread_id=?1 AND status IN ('queued','preparing','starting','running','waiting')",
                [first.thread_id.as_str()],
            )?,
            1,
            "provider turn remains active until the fixture records settlement",
        );
    }
    let pending_effect = board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await
        .expect_err("a pending provider start effect still owns the checkout");
    assert!(
        pending_effect.message.contains("checkout"),
        "{}",
        pending_effect.message
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(
            conn.execute(
                "UPDATE orchestration_v2_effect_outbox SET status='succeeded'
                 WHERE thread_id=?1 AND effect_type='provider-turn.start' AND status='pending'",
                [first.thread_id.as_str()],
            )?,
            1,
        );
    }
    board
        .start_stage(&manual_input(&orch, &cards[1], "TSK-B")?)
        .await?;
    assert_started(&orch, &cards[1], 1)?;
    Ok(())
}
