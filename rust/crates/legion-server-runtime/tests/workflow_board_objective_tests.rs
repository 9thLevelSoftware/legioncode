#![forbid(unsafe_code)]
#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_objective_support/integration.rs"]
mod objective_integration;
#[path = "workflow_board_objective_support/release_checks.rs"]
mod objective_release_checks;
#[path = "workflow_board_objective_support/review.rs"]
mod objective_review;
#[path = "workflow_board_objective_support/result_restart.rs"]
mod result_restart;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;
use legion_contracts::workflow_board::objective::{
    AuthorizeExecutionObjectiveInput, ExecutionObjectiveStatus,
};
use legion_persistence::auth_mutations::{
    IssueSessionInput, issue_scoped_session_at, revoke_session_at,
};
use legion_persistence::execution_objective_repo::{
    authorize_objective, get_objective, prepare_dispatch,
};
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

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

fn assert_ship_objective_waits(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    reason: &str,
) -> TestResult {
    let value = board.get_execution_objective("finish-in-ship")?;
    assert_eq!(value.status, ExecutionObjectiveStatus::Blocked);
    assert_eq!(value.accepted_changes.len(), 0);
    assert!(
        value
            .blocker
            .as_deref()
            .is_some_and(|message| message.contains(reason)),
        "{:?}",
        value.blocker
    );
    Ok(())
}

async fn resume_ship_objective(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    actor: &str,
    session: &str,
) -> TestResult {
    let existing = board.get_execution_objective("finish-in-ship")?;
    board
        .set_execution_objective_status(
            actor,
            session,
            &existing.objective_id,
            existing.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    Ok(())
}

async fn record_ship_acceptance(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: &str,
    session: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    use serde_json::json;
    let detail = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    let stage = board
        .start_stage(&serde_json::from_value(
            json!({"cardId":card,"expectedRevision":detail.summary.revision,"stage":"review"}),
        )?)
        .await?;
    let (review, verdict) = board
        .record_review_from_stage(
            card.as_str(),
            stage.stage_run_id.as_str(),
            "pass",
            Some("Inspected approved local fixture source and the completed task"),
            &[],
        )
        .await?;
    assert_eq!(verdict, "pass");
    let observation = board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({
        "cardId":card,"expectedRevision":review.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Inspected current approved source","expectedProductSnapshotDigest":review.ship_readiness.as_ref().and_then(|ready| ready.product_snapshot_digest.as_deref())
    }))?, actor, session).await?;
    let accepted = board.approve_delivery_authenticated(&serde_json::from_value(json!({
        "cardId":card,"expectedRevision":observation.revision,"expectedProductSnapshotDigest":observation.ship_readiness.product_snapshot_digest
    }))?, actor, session).await?;
    Ok(accepted.delivery_receipt.id)
}

#[tokio::test]
async fn automatic_verification_records_one_exact_receipt_after_execute() -> TestResult {
    Box::pin(automatic_verification_fixture(false)).await
}

#[tokio::test]
async fn interrupted_automatic_verification_never_respawns_after_reopen() -> TestResult {
    Box::pin(automatic_verification_fixture(true)).await
}

async fn automatic_verification_fixture(interrupt: bool) -> TestResult {
    use legion_contracts::workflow_board::objective_rpc::ExecutionObjectiveCommandInput;
    use legion_persistence::auth_mutations::issue_scoped_session;
    use serde_json::json;
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-A", vec!["src/work.txt"], vec![], &[])],
        vec![serde_json::from_value(
            json!({"id":"CHK-AUTO","argv":["git","--version"]}),
        )?],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("automatic-reviewer"),
        )?
    };
    let input: ExecutionObjectiveCommandInput = serde_json::from_value(json!({
        "projectId":"proj-board-1","action":{"type":"authorize","objectiveId":"automatic",
        "cardIds":[card],"maxDispatches":1,
        "verification":{"cardId":card,"checkId":"CHK-AUTO","automatic":true}}
    }))?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    board.process_execution_objectives().await;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [card.as_str()],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
    }
    settle_fixture(&orch, card.as_str())?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "UPDATE workflow_board_stage_runs SET ended_at='2026-01-01T00:00:00Z' WHERE card_id=?1",
            [card.as_str()],
        )?;
    }
    if interrupt {
        commit_interrupted_claim(&orch)?;
        return Box::pin(prove_interrupted_claim(
            &orch,
            &board,
            card.as_str(),
            &human,
        ))
        .await;
    }
    board.process_execution_objectives().await;
    let done = board.get_execution_objective("automatic")?;
    assert_eq!(done.status, ExecutionObjectiveStatus::ExecutionComplete);
    let gate = done.verification.ok_or("gate")?;
    let receipt = gate.receipt_id.clone().ok_or("receipt")?;
    assert_eq!(
        gate.dispatch_claim.as_ref().ok_or("claim")?.receipt_id,
        receipt
    );
    // Restore the committed claim/receipt boundary before objective completion.
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let mut recovering = get_objective(&conn, "automatic")?;
        recovering.status = ExecutionObjectiveStatus::Running;
        recovering.verification.as_mut().ok_or("gate")?.receipt_id = None;
        conn.execute("UPDATE workflow_execution_objectives SET status='running',snapshot_json=?1 WHERE objective_id='automatic'",[serde_json::to_string(&recovering)?])?;
        let path: String = conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name='main'",
            [],
            |r| r.get(0),
        )?;
        let reopened = legion_persistence::SqliteStore::open(path)?;
        assert_eq!(
            get_objective(reopened.connection(), "automatic")?.status,
            ExecutionObjectiveStatus::Running
        );
    }
    board.process_execution_objectives().await;
    assert_eq!(
        board.get_execution_objective("automatic")?.status,
        ExecutionObjectiveStatus::ExecutionComplete
    );
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    let recorded: String = conn.query_row(
        "SELECT id FROM workflow_board_check_receipts WHERE card_id=?1",
        [card.as_str()],
        |r| r.get(0),
    )?;
    assert_eq!(recorded, receipt);
    Ok(())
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
fn assert_started(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    expected: i64,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute'",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(count, expected);
    Ok(())
}
fn settle_fixture(orch: &legion_orchestrator::Orchestrator, card: &str) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    conn.execute("UPDATE workflow_board_stage_runs SET status='completed' WHERE card_id=?1 AND stage='execute'",[card])?;
    conn.execute(
        "UPDATE orchestration_v2_projection_runs SET status='completed' WHERE thread_id IN
           (SELECT thread_id FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute')",
        [card],
    )?;
    conn.execute(
        "UPDATE orchestration_v2_effect_outbox SET status='succeeded'
         WHERE effect_type IN ('provider-turn.start','provider-turn.restart') AND thread_id IN
           (SELECT thread_id FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute')",
        [card],
    )?;
    conn.execute(
        "UPDATE workflow_board_tasks SET status='completed' WHERE card_id=?1",
        [card],
    )?;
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

fn budget_objective_input(id: &str, scope: Vec<String>) -> AuthorizeExecutionObjectiveInput {
    AuthorizeExecutionObjectiveInput {
        objective_id: id.into(),
        project_id: "proj-board-1".into(),
        environment_id: "env-board-test".into(),
        card_ids: scope,
        max_dispatches: 1,
        verification: None,
        review: None,
        reviews: None,
        wait_for_change_acceptance: None,
    }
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

fn manual_input(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    task: &str,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardStartStageInput,
    Box<dyn std::error::Error>,
> {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let revision: i64 = conn.query_row(
        "SELECT revision FROM workflow_board_cards WHERE card_id=?1",
        [card],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_value(
        serde_json::json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":task}),
    )?)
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

async fn assert_manual_check_admission(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    owner: &str,
    alias: &str,
) -> TestResult {
    let denied = board
        .run_planned_check(alias, "CHK-ADMISSION", None)
        .await
        .expect_err("an aliased checkout is owned by an Execute writer");
    assert!(denied.message.contains("checkout"), "{}", denied.message);
    board
        .run_planned_check(owner, "CHK-ADMISSION", None)
        .await?;
    Ok(())
}

fn add_detached_worktree(root: &str, worktree: &std::path::Path) -> TestResult {
    let added = std::process::Command::new("git")
        .current_dir(root)
        .args(["worktree", "add", "--detach"])
        .arg(worktree)
        .output()?;
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    Ok(())
}

fn move_card_to_project_alias(orch: &legion_orchestrator::Orchestrator, card: &str) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    conn.execute(
        "INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at)
         SELECT 'alias-project','Alias',workspace_root || '/.',scripts_json,created_at,updated_at
         FROM projection_projects WHERE project_id='proj-board-1'",
        [],
    )?;
    conn.execute(
        "UPDATE workflow_board_cards SET project_id='alias-project' WHERE card_id=?1",
        [card],
    )?;
    Ok(())
}

fn commit_interrupted_claim(orch: &legion_orchestrator::Orchestrator) -> TestResult {
    use legion_contracts::workflow_board::objective::ObjectiveCheckDispatchClaim;
    use legion_persistence::execution_objective_repo::{
        prepare_dispatch_with_verification, verification::claim_automatic_dispatch,
    };
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    prepare_dispatch_with_verification(&conn, "automatic", "env-board-test", now, |_, _, _| {
        Err(
            legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                "unexpected callback".into(),
            ),
        )
    })?;
    // A committed reservation with no child/receipt models a stop immediately before spawn.
    let claim = ObjectiveCheckDispatchClaim {
        receipt_id: "rcpt-fixed-before-spawn".into(),
        snapshot_digest: "sha256:snapshot".into(),
        source_digest: "sha256:source".into(),
        runner_digest: "sha256:runner".into(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let now = i64::try_from(now)?;
    claim_automatic_dispatch(&conn, "automatic", "env-board-test", now, claim.clone())?;
    assert!(claim_automatic_dispatch(&conn, "automatic", "env-board-test", now, claim).is_err());
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |r| r.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    assert!(
        get_objective(reopened.connection(), "automatic")?
            .verification
            .ok_or("gate")?
            .dispatch_claim
            .is_some()
    );
    drop(conn);
    Ok(())
}

async fn prove_interrupted_claim(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::workflow_board::ProjectWorkflowBoardService,
    card: &str,
    human: &legion_persistence::auth_mutations::IssuedSession,
) -> TestResult {
    board.process_execution_objectives().await;
    let blocked = board.get_execution_objective("automatic")?;
    assert_eq!(blocked.status, ExecutionObjectiveStatus::Blocked);
    assert!(
        blocked
            .blocker
            .as_deref()
            .is_some_and(|text| text.contains("automatic retry is disabled"))
    );
    board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "automatic",
            blocked.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
    }
    board.run_planned_check(card, "CHK-AUTO", None).await?;
    let stopped = board.get_execution_objective("automatic")?;
    board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "automatic",
            stopped.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    let wrong = board.get_execution_objective("automatic")?;
    assert_eq!(wrong.status, ExecutionObjectiveStatus::Blocked);
    assert!(
        wrong
            .blocker
            .as_deref()
            .is_some_and(|text| text.contains("exact claimed receipt"))
    );
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_check_receipts WHERE card_id=?1",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(count, 1);
    Ok(())
}
