use super::*;

#[tokio::test]
async fn objective_waits_for_current_authenticated_ship_acceptance_on_every_card() -> TestResult {
    use serde_json::json;
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let mut cards = Vec::new();
    for task in ["first", "second"] {
        let (card, _) = Box::pin(setup_approved_m3_card(
            &board,
            None,
            vec![m3_task(task, vec!["work.txt"], vec![], &[])],
            vec![],
            vec![serde_json::from_value(
                json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
            )?],
        ))
        .await?;
        cards.push(card);
    }
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("ship-objective-owner"),
        )?
    };
    let input = serde_json::from_value(json!({"projectId":"proj-board-1","action":{
        "type":"authorize","objectiveId":"finish-in-ship","cardIds":cards,
        "maxDispatches":2,"waitForChangeAcceptance":true
    }}))?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    for card in &cards {
        board.process_execution_objectives().await;
        settle_fixture(&orch, card.as_str())?;
    }
    board.process_execution_objectives().await;
    assert_ship_objective_waits(&board, cards[0].as_str())?;

    let first = Box::pin(record_ship_acceptance(
        &board,
        &cards[0],
        &human.subject,
        &human.session_id,
    ))
    .await?;
    Box::pin(resume_ship_objective(
        &board,
        &human.subject,
        &human.session_id,
    ))
    .await?;
    assert_ship_objective_waits(&board, cards[1].as_str())?;
    let second = Box::pin(record_ship_acceptance(
        &board,
        &cards[1],
        &human.subject,
        &human.session_id,
    ))
    .await?;

    let source = std::path::Path::new(&root).join("README.md");
    let accepted_bytes = std::fs::read(&source)?;
    std::fs::write(&source, "drift after acceptance")?;
    Box::pin(resume_ship_objective(
        &board,
        &human.subject,
        &human.session_id,
    ))
    .await?;
    assert_ship_objective_waits(&board, "Source changed after accepting")?;
    std::fs::write(source, accepted_bytes)?;

    Box::pin(resume_ship_objective(
        &board,
        &human.subject,
        &human.session_id,
    ))
    .await?;
    let complete = board.get_execution_objective("finish-in-ship")?;
    assert_eq!(complete.status, ExecutionObjectiveStatus::ExecutionComplete);
    assert_eq!(
        complete
            .accepted_changes
            .iter()
            .map(|change| &change.receipt_id)
            .collect::<Vec<_>>(),
        [&first, &second]
    );
    for card in &cards {
        assert_started(&orch, card.as_str(), 1)?;
    }
    Ok(())
}

#[tokio::test]
async fn automatic_verification_records_one_exact_receipt_after_execute() -> TestResult {
    Box::pin(automatic_verification_fixture(false)).await
}

#[tokio::test]
async fn interrupted_automatic_verification_never_respawns_after_reopen() -> TestResult {
    Box::pin(automatic_verification_fixture(true)).await
}

#[tokio::test]
async fn verification_objective_requires_new_current_receipt_before_completion() -> TestResult {
    use legion_contracts::workflow_board::objective_rpc::ExecutionObjectiveCommandInput;
    use legion_persistence::auth_mutations::issue_scoped_session;
    use serde_json::json;
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let (card, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-A", vec!["src/work.txt"], vec![], &[])],
        vec![serde_json::from_value(
            json!({"id":"CHK-W09","argv":["git","--version"]}),
        )?],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    board
        .run_planned_check(card.as_str(), "CHK-W09", Some(revision))
        .await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("objective-reviewer"),
        )?
    };
    let authorize: ExecutionObjectiveCommandInput = serde_json::from_value(json!({
        "projectId":"proj-board-1","action":{"type":"authorize","objectiveId":"verification",
          "cardIds":[card],"maxDispatches":1,"verification":{"cardId":card,"checkId":"CHK-W09"}}
    }))?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &authorize)
        .await?;
    board.process_execution_objectives().await;
    assert_started(&orch, card.as_str(), 1)?;
    settle_fixture(&orch, card.as_str())?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_stage_runs SET ended_at='2026-01-01T00:00:00Z' WHERE card_id=?1 AND stage='execute'", [card.as_str()])?;
    }
    board.process_execution_objectives().await;
    let missing = board.get_execution_objective("verification")?;
    assert_eq!(missing.status, ExecutionObjectiveStatus::Blocked);
    assert!(
        missing
            .blocker
            .as_deref()
            .is_some_and(|reason| reason.contains("Run planned check"))
    );
    board
        .run_planned_check(card.as_str(), "CHK-W09", None)
        .await?;
    let changed = std::path::Path::new(&root).join("README.md");
    let original = std::fs::read(&changed)?;
    std::fs::write(&changed, "Changed after the planned check")?;
    board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "verification",
            missing.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    let stale = board.get_execution_objective("verification")?;
    assert_eq!(stale.status, ExecutionObjectiveStatus::Blocked);
    assert!(
        stale
            .blocker
            .as_deref()
            .is_some_and(|reason| reason.contains("source"))
    );
    std::fs::write(changed, original)?;
    board
        .run_planned_check(card.as_str(), "CHK-W09", None)
        .await?;
    board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "verification",
            stale.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    let done = board.get_execution_objective("verification")?;
    assert_eq!(done.status, ExecutionObjectiveStatus::ExecutionComplete);
    assert!(serde_json::to_value(done)?["verification"]["receiptId"].is_string());
    Ok(())
}

#[tokio::test]
async fn objective_reserves_once_across_cards_and_blocks_revoked_authority() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let mut cards = Vec::new();
    for id in ["TSK-A", "TSK-B"] {
        let (card,_)=Box::pin(setup_approved_m3_card(&board,None,vec![m3_task(id,vec!["src/work.txt"],vec![],&[])],vec![],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}))?])).await?;
        cards.push(card.as_str().to_owned());
    }
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let now = 1_800_000_000_000;
    let grant = issue_scoped_session_at(
        &conn,
        IssueSessionInput {
            subject: Some("objective-human".into()),
            scopes: vec!["orchestration:operate".into()],
            ..IssueSessionInput::default()
        },
        now,
    )?;
    let input = AuthorizeExecutionObjectiveInput {
        objective_id: "objective".into(),
        project_id: "proj-board-1".into(),
        environment_id: "env-board-test".into(),
        card_ids: cards.clone(),
        max_dispatches: 2,
        verification: None,
        review: None,
        reviews: None,
        wait_for_change_acceptance: None,
    };
    authorize_objective(&conn, "objective-human", &grant.session_id, &input, now)?;
    let first = prepare_dispatch(&conn, "objective", "env-board-test", now)?
        .ok_or("first dispatch missing")?;
    assert_eq!(first.card_id, cards[0]);
    assert_eq!(
        prepare_dispatch(&conn, "objective", "env-board-test", now)?,
        Some(first.clone())
    );
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |r| r.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    assert_eq!(
        prepare_dispatch(reopened.connection(), "objective", "env-board-test", now)?,
        Some(first.clone())
    );
    revoke_session_at(&conn, &grant.session_id, now)?;
    assert!(prepare_dispatch(&conn, "objective", "env-board-test", now)?.is_none());
    let stopped = get_objective(&conn, "objective")?;
    assert_eq!(stopped.status, ExecutionObjectiveStatus::Blocked);
    assert!(stopped.blocker.ok_or("blocker")?.contains("grant"));
    Ok(())
}

#[tokio::test]
async fn objective_worker_dispatches_multiple_cards_without_accepting_changes() -> TestResult {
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
    let input = AuthorizeExecutionObjectiveInput {
        objective_id: "multi".into(),
        project_id: "proj-board-1".into(),
        environment_id: "env-board-test".into(),
        card_ids: cards.clone(),
        max_dispatches: 2,
        verification: None,
        review: None,
        reviews: None,
        wait_for_change_acceptance: None,
    };
    board.authorize_execution_objective("objective-human", &session.session_id, &input)?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[0], 1)?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[0], 1)?;
    let current = board.get_execution_objective("multi")?;
    let paused = board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "multi",
            current.revision,
            ExecutionObjectiveStatus::Paused,
        )
        .await?;
    settle_fixture(&orch, &cards[0])?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[1], 0)?;
    board
        .set_execution_objective_status(
            "objective-human",
            &session.session_id,
            "multi",
            paused.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    assert_started(&orch, &cards[1], 1)?;
    settle_fixture(&orch, &cards[1])?;
    board.process_execution_objectives().await;
    assert_eq!(
        board.get_execution_objective("multi")?.status,
        ExecutionObjectiveStatus::ExecutionComplete
    );
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let deliveries: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_delivery_receipts",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(deliveries, 0);
    Ok(())
}

#[tokio::test]
async fn objective_blocks_checkout_switch_and_notifies_only_changed_revision() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-A", vec!["src/work.txt"], vec![], &[])],
        vec![],
        vec![serde_json::from_value(
            serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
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
    board.authorize_execution_objective(
        "objective-human",
        &session.session_id,
        &AuthorizeExecutionObjectiveInput {
            objective_id: "branch".into(),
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
    let switched = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["checkout", "-b", "changed-checkout"])
        .output()?;
    assert!(switched.status.success());
    let mut changes = board.subscribe_changes();
    board.process_execution_objectives().await;
    let blocked = board.get_execution_objective("branch")?;
    assert_eq!(blocked.status, ExecutionObjectiveStatus::Blocked);
    assert!(blocked.blocker.ok_or("reason")?.contains("branch"));
    assert_started(&orch, card.as_str(), 0)?;
    assert_eq!(changes.try_recv()?, "proj-board-1");
    assert_eq!(changes.try_recv()?, "proj-board-1");
    assert!(changes.try_recv().is_err());
    board.process_execution_objectives().await;
    assert!(changes.try_recv().is_err());
    Ok(())
}
