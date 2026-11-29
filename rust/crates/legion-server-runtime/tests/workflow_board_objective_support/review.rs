use super::{TestResult, m3_task, setup_approved_m3_card, setup_m2_board};
use legion_contracts::workflow_board::objective_rpc::ExecutionObjectiveCommandInput;
use serde_json::json;

#[tokio::test]
async fn objective_reviews_run_in_authored_order_without_reusing_attempts() -> TestResult {
    for scenario in ["complete", "budget", "priorDrift"] {
        Box::pin(prove_ordered_reviews(scenario)).await?;
    }
    Ok(())
}

async fn prove_ordered_reviews(scenario: &str) -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let mut cards = Vec::new();
    for task in ["one", "two"] {
        let (card, _) = Box::pin(setup_approved_m3_card(
            &board,
            None,
            vec![m3_task(task, vec!["work.txt"], vec![], &[])],
            vec![],
            vec![serde_json::from_value(
                json!({"criterionId":"AC","method":"manual","procedure":"Inspect work"}),
            )?],
        ))
        .await?;
        cards.push(card);
    }
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("ordered-owner"),
        )?
    };
    let input: ExecutionObjectiveCommandInput = serde_json::from_value(json!({
        "projectId":"proj-board-1", "action":{"type":"authorize","objectiveId":"ordered-reviews",
        "cardIds":cards, "maxDispatches":if scenario=="budget" {3} else {4},"reviews":[{"cardId":cards[1]},{"cardId":cards[0]}]}
    }))?;
    assert_invalid_review_lists(&board, &human.subject, &human.session_id, &input).await?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    for card in &cards {
        board.process_execution_objectives().await;
        super::settle_fixture(&orch, card.as_str())?;
    }
    board.process_execution_objectives().await;
    for (index, card) in cards.iter().rev().enumerate() {
        let running = board.get_execution_objective("ordered-reviews")?;
        let gate = running.review.as_ref().ok_or("active Review")?;
        assert_eq!(gate.card_id, card.as_str());
        assert_eq!(running.completed_reviews.len(), index);
        let (stage, thread, count) = review_attempt(&orch, card.as_str())?;
        assert_eq!(count, 1);
        assert_reopened_review(&orch, &running)?;
        if index == 1 {
            assert_ordered_review_admission(&board, &orch, card.as_str(), gate).await?;
            pause_reopen_resume_review(&board, &orch, &human.subject, &human.session_id, &running)
                .await?;
        }
        board.process_execution_objectives().await;
        assert_eq!(
            review_attempt(&orch, card.as_str())?,
            (stage.clone(), thread.clone(), 1)
        );
        board
            .record_review_from_stage(
                card.as_str(),
                &stage,
                "pass",
                Some("Reviewed current work"),
                &[],
            )
            .await?;
        settle_provider(&orch, &thread)?;
        board.process_execution_objectives().await;
        if index == 0 {
            assert_eq!(
                board.get_execution_objective("ordered-reviews")?.status,
                legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Running
            );
            if scenario == "priorDrift" {
                std::fs::write(
                    std::path::Path::new(&root).join("README.md"),
                    "changed after first Review",
                )?;
            }
            board.process_execution_objectives().await;
            if scenario != "complete" {
                let blocked = board.get_execution_objective("ordered-reviews")?;
                assert_eq!(
                    blocked.status,
                    legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Blocked
                );
                assert_eq!(blocked.completed_reviews.len(), 1);
                let conn = orch.sink().db().lock().map_err(|_| "lock")?;
                assert_eq!(conn.query_row("SELECT count(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='review'",[cards[0].as_str()],|row|row.get::<_,u32>(0))?,0);
                return Ok(());
            }
        }
    }
    let done = board.get_execution_objective("ordered-reviews")?;
    assert_ordered_review_completion(&done, cards[1].as_str())
}

async fn assert_ordered_review_admission(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    gate: &legion_contracts::workflow_board::objective::ObjectiveReview,
) -> TestResult {
    assert_review_excludes_alias(board, orch).await?;
    let claim = gate.dispatch_claim.as_ref().ok_or("second Review claim")?;
    let forbidden = board.start_stage(&serde_json::from_value(json!({
        "cardId":card,"expectedRevision":1,"stage":"review","stableLaunchKey":claim.stable_launch_key
    }))?).await.expect_err("a public stage launch cannot reuse the reserved Review namespace");
    assert!(forbidden.message.contains("reserved"));
    Ok(())
}

fn assert_ordered_review_completion(
    done: &legion_contracts::workflow_board::objective::ExecutionObjective,
    first: &str,
) -> TestResult {
    let mut collision = done.clone();
    collision.objective_id = "a".into();
    let later = legion_persistence::execution_objective_repo::review::stable_launch_key(&collision);
    collision.objective_id = "a:2".into();
    collision.completed_reviews.clear();
    let legacy_key =
        legion_persistence::execution_objective_repo::review::stable_launch_key(&collision);
    assert_ne!(
        later, legacy_key,
        "different objective scopes require disjoint Review keys"
    );
    assert_eq!(
        done.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::ExecutionComplete
    );
    assert_eq!(done.completed_reviews[0].card_id, first);
    assert_ne!(
        done.completed_reviews[0]
            .dispatch_claim
            .as_ref()
            .ok_or("first claim")?
            .stable_launch_key,
        done.review
            .as_ref()
            .and_then(|gate| gate.dispatch_claim.as_ref())
            .ok_or("second claim")?
            .stable_launch_key
    );
    Ok(())
}

async fn pause_reopen_resume_review(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    actor: &str,
    session: &str,
    running: &legion_contracts::workflow_board::objective::ExecutionObjective,
) -> TestResult {
    use legion_contracts::workflow_board::objective::ExecutionObjectiveStatus;
    let paused = board
        .set_execution_objective_status(
            actor,
            session,
            &running.objective_id,
            running.revision,
            ExecutionObjectiveStatus::Paused,
        )
        .await?;
    assert_reopened_review(orch, &paused)?;
    board
        .set_execution_objective_status(
            actor,
            session,
            &paused.objective_id,
            paused.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    Ok(())
}

async fn assert_invalid_review_lists(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    actor: &str,
    session: &str,
    input: &ExecutionObjectiveCommandInput,
) -> TestResult {
    let source = serde_json::to_value(input)?;
    let targets = source["action"]["reviews"]
        .as_array()
        .ok_or("Review targets")?;
    for targets in [
        json!([]),
        json!([targets[0], targets[0]]),
        json!([{"cardId":"outside-scope"}]),
    ] {
        let mut malformed = source.clone();
        malformed["action"]["reviews"] = targets;
        let request = serde_json::from_value(malformed)?;
        assert!(
            board
                .apply_execution_objective_command(actor, session, &request)
                .await
                .is_err()
        );
    }
    let mut ambiguous = source;
    ambiguous["action"]["review"] = ambiguous["action"]["reviews"][0].clone();
    assert!(
        board
            .apply_execution_objective_command(actor, session, &serde_json::from_value(ambiguous)?)
            .await
            .is_err()
    );
    Ok(())
}

fn assert_reopened_review(
    orch: &legion_orchestrator::Orchestrator,
    expected: &legion_contracts::workflow_board::objective::ExecutionObjective,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |row| row.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    assert_eq!(
        &legion_persistence::execution_objective_repo::get_objective(
            reopened.connection(),
            &expected.objective_id
        )?,
        expected
    );
    Ok(())
}

#[tokio::test]
async fn objective_review_requires_its_fresh_independent_passing_attempt() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-REVIEW", vec!["work.txt"], vec![], &[])],
        Vec::new(),
        vec![serde_json::from_value(
            json!({"criterionId":"AC-REVIEW", "method":"manual", "procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    record_prior_review(&board, &orch, &card).await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("review-objective"),
        )?
    };
    let input: ExecutionObjectiveCommandInput = serde_json::from_value(json!({
        "projectId":"proj-board-1", "action":{"type":"authorize","objectiveId":"review-objective",
        "cardIds":[card], "maxDispatches":2,"review":{"cardId":card}}
    }))?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    board.process_execution_objectives().await;
    super::settle_fixture(&orch, card.as_str())?;
    board.process_execution_objectives().await;
    let current = board.get_execution_objective("review-objective")?;
    assert_eq!(
        current.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Running
    );
    let (stage, thread, count) = review_attempt(&orch, card.as_str())?;
    assert_eq!(count, 2);
    let alias = assert_review_excludes_alias(&board, &orch).await?;
    board.process_execution_objectives().await;
    assert_eq!(review_attempt(&orch, card.as_str())?.2, 2);
    let (reviewed, verdict) = board
        .record_review_from_stage(
            card.as_str(),
            &stage,
            "pass",
            Some("Inspected current work"),
            &[],
        )
        .await?;
    assert_eq!(verdict, "pass");
    let receipt = reviewed.review_report.ok_or("review receipt")?.review_id;
    let held = board
        .start_stage(&super::manual_input(&orch, &alias, "TSK-ALIAS")?)
        .await
        .expect_err("Review provider or queued start still owns the checkout");
    assert!(held.message.contains("checkout"), "{}", held.message);
    settle_provider(&orch, &thread)?;
    board.process_execution_objectives().await;
    let finished = board.get_execution_objective("review-objective")?;
    assert_eq!(
        finished.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::ExecutionComplete
    );
    assert_eq!(
        finished.review.ok_or("Review gate")?.review_id.as_deref(),
        Some(receipt.as_str())
    );
    assert_unaccepted(&orch, card.as_str())?;
    board
        .start_stage(&super::manual_input(&orch, &alias, "TSK-ALIAS")?)
        .await?;
    Ok(())
}

fn assert_unaccepted(orch: &legion_orchestrator::Orchestrator, card: &str) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    let (stage, approvals, delivered): (String, i64, i64) = conn.query_row(
        "SELECT stage,(SELECT count(*) FROM workflow_board_approvals WHERE card_id=?1),(SELECT count(*) FROM workflow_board_delivery_receipts WHERE card_id=?1) FROM workflow_board_cards WHERE card_id=?1",[card],|row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
    assert_eq!(stage, "execute");
    assert_eq!(approvals, 2);
    assert_eq!(delivered, 0);
    Ok(())
}

async fn assert_review_excludes_alias(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
) -> Result<String, Box<dyn std::error::Error>> {
    let (alias, _) = Box::pin(setup_approved_m3_card(
        board,
        None,
        vec![m3_task("TSK-ALIAS", vec!["other.txt"], vec![], &[])],
        Vec::new(),
        vec![serde_json::from_value(
            json!({"criterionId":"AC-ALIAS","method":"manual","procedure":"Inspect other work"}),
        )?],
    ))
    .await?;
    super::move_card_to_project_alias(orch, alias.as_str())?;
    let denied = board
        .start_stage(&super::manual_input(orch, alias.as_str(), "TSK-ALIAS")?)
        .await
        .expect_err("objective Review holds aliased checkout");
    assert!(denied.message.contains("checkout"), "{}", denied.message);
    Ok(alias.to_string())
}

async fn record_prior_review(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::ids::WorkflowCardId,
) -> TestResult {
    let revision = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::workflow_board_repo::get_card_detail(&conn, card.as_str())?
            .card
            .revision
    };
    let start = board
        .start_stage(&serde_json::from_value(json!({
            "cardId":card,"expectedRevision":revision,"stage":"review"
        }))?)
        .await?;
    board
        .record_review_from_stage(
            card.as_str(),
            start.stage_run_id.as_str(),
            "pass",
            Some("Prior review"),
            &[],
        )
        .await?;
    settle_provider(orch, start.thread_id.as_str())?;
    Ok(())
}

fn review_attempt(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> Result<(String, String, i64), Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    Ok(conn.query_row("SELECT id,thread_id,(SELECT count(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='review') FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='review' ORDER BY attempt DESC LIMIT 1",[card],|row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?)
}

fn settle_provider(orch: &legion_orchestrator::Orchestrator, thread: &str) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    conn.execute(
        "UPDATE orchestration_v2_projection_runs SET status='completed' WHERE thread_id=?1",
        [thread],
    )?;
    conn.execute("UPDATE orchestration_v2_effect_outbox SET status='succeeded' WHERE thread_id=?1 AND effect_type IN ('provider-turn.start','provider-turn.restart')",[thread])?;
    Ok(())
}

#[tokio::test]
async fn objective_review_blocks_findings_drift_revocation_budget_and_uncertain_restart()
-> TestResult {
    for scenario in [
        "findings",
        "drift",
        "revoked",
        "budget",
        "interrupted",
        "launchChanged",
    ] {
        prove_review_blocker(scenario).await?;
    }
    Ok(())
}

async fn prove_review_blocker(scenario: &str) -> TestResult {
    let ((_tmp, orch, board, root), card, human) =
        setup_review_objective(if scenario == "budget" { 1 } else { 2 }).await?;
    board.process_execution_objectives().await;
    super::settle_fixture(&orch, card.as_str())?;
    match scenario {
        "interrupted" => interrupted_review_claim(&orch)?,
        "revoked" => {
            let conn = orch.sink().db().lock().map_err(|_| "lock")?;
            legion_persistence::auth_mutations::revoke_session_at(
                &conn,
                &human.session_id,
                current_millis()?,
            )?;
        }
        "launchChanged" => {
            let conn = orch.sink().db().lock().map_err(|_| "lock")?;
            conn.execute(
                "UPDATE workflow_board_cards SET runtime_mode='read-only' WHERE card_id=?1",
                [card.as_str()],
            )?;
        }
        _ => {}
    }
    board.process_execution_objectives().await;
    if matches!(scenario, "findings" | "drift") {
        let (stage, thread, _) = review_attempt(&orch, card.as_str())?;
        let verdict = if scenario == "findings" {
            "findings"
        } else {
            "pass"
        };
        let findings = if scenario == "findings" {
            vec![(
                "review-finding".into(),
                "major".into(),
                None,
                None,
                None,
                "Required behavior is incomplete".into(),
            )]
        } else {
            Vec::new()
        };
        board
            .record_review_from_stage(
                card.as_str(),
                &stage,
                verdict,
                Some("Review result"),
                &findings,
            )
            .await?;
        settle_provider(&orch, &thread)?;
        if scenario == "drift" {
            std::fs::write(
                std::path::Path::new(&root).join("README.md"),
                "Changed after Review",
            )?;
        }
        board.process_execution_objectives().await;
    }
    let blocked = board.get_execution_objective("review-failure")?;
    assert_eq!(
        blocked.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Blocked,
        "{scenario}: {:?}",
        blocked.blocker
    );
    assert!(
        blocked.review.ok_or("gate")?.review_id.is_none(),
        "{scenario}"
    );
    if !matches!(scenario, "findings" | "drift") {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='review'",
            [card.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(count, 0, "{scenario}");
    }
    Ok(())
}

type ReviewSetup = (
    super::workflow_board_m2_support::M2BoardSetup,
    legion_contracts::ids::WorkflowCardId,
    legion_persistence::auth_mutations::IssuedSession,
);

async fn setup_review_objective(budget: u32) -> Result<ReviewSetup, Box<dyn std::error::Error>> {
    let setup = setup_m2_board()?;
    let (_, orch, board, _) = &setup;
    let (card, _) = Box::pin(setup_approved_m3_card(
        board,
        None,
        vec![m3_task("TSK-REVIEW", vec!["work.txt"], vec![], &[])],
        Vec::new(),
        vec![serde_json::from_value(
            json!({"criterionId":"AC-REVIEW","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("review-objective"),
        )?
    };
    let input = serde_json::from_value(
        json!({"projectId":"proj-board-1","action":{"type":"authorize","objectiveId":"review-failure","cardIds":[card],"maxDispatches":budget,"review":{"cardId":card}}}),
    )?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    Ok((setup, card, human))
}

fn interrupted_review_claim(orch: &legion_orchestrator::Orchestrator) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    legion_persistence::execution_objective_repo::prepare_dispatch(
        &conn,
        "review-failure",
        "env-board-test",
        current_millis()?,
    )?;
    legion_persistence::execution_objective_repo::review::claim_dispatch(
        &conn,
        "review-failure",
        "env-board-test",
        current_millis()?,
        legion_contracts::workflow_board::objective::ObjectiveReviewClaim {
            stable_launch_key: "objective:review-failure:review".into(),
            source_digest: "captured-source".into(),
            snapshot_digest: "captured-snapshot".into(),
        },
    )?;
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |row| row.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    assert!(
        legion_persistence::execution_objective_repo::get_objective(
            reopened.connection(),
            "review-failure"
        )?
        .review
        .ok_or("gate")?
        .dispatch_claim
        .is_some()
    );
    Ok(())
}

fn current_millis() -> Result<i64, Box<dyn std::error::Error>> {
    Ok(i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}

#[tokio::test]
async fn objective_review_revalidates_exact_check_on_an_independent_checkout() -> TestResult {
    for replace in [false, true] {
        prove_review_check_binding(replace).await?;
    }
    Ok(())
}

async fn prove_review_check_binding(replace: bool) -> TestResult {
    let (tmp, orch, board, root) = setup_m2_board()?;
    let check_root = tmp.path().join("verification-checkout");
    super::add_detached_worktree(&root, &check_root)?;
    let mut cards = Vec::new();
    for is_check in [false, true] {
        let strategy = is_check.then(|| {
            legion_contracts::orchestration::WorkspaceStrategy::ExistingWorktree {
                worktree_path: check_root.to_string_lossy().into_owned(),
                branch: None,
            }
        });
        let checks = if is_check {
            vec![serde_json::from_value(
                json!({"id":"CHK-EXACT","argv":["git","--version"]}),
            )?]
        } else {
            Vec::new()
        };
        let (card,_)=Box::pin(setup_approved_m3_card(&board,strategy,vec![m3_task("TSK-READY",vec!["work.txt"],vec![],&[])],checks,vec![serde_json::from_value(json!({"criterionId":"AC-READY","method":"manual","procedure":"Inspect ready work"}))?])).await?;
        cards.push(card);
    }
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        for card in &cards {
            conn.execute(
                "UPDATE workflow_board_tasks SET status='completed' WHERE card_id=?1",
                [card.as_str()],
            )?;
        }
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("independent-check"),
        )?
    };
    let input = serde_json::from_value(
        json!({"projectId":"proj-board-1","action":{"type":"authorize","objectiveId":"independent-check","cardIds":cards,"maxDispatches":1,"verification":{"cardId":cards[1],"checkId":"CHK-EXACT"},"review":{"cardId":cards[0]}}}),
    )?;
    board
        .apply_execution_objective_command(&human.subject, &human.session_id, &input)
        .await?;
    board
        .run_planned_check(cards[1].as_str(), "CHK-EXACT", None)
        .await?;
    board.process_execution_objectives().await;
    let (stage, thread, _) = review_attempt(&orch, cards[0].as_str())?;
    board
        .record_review_from_stage(cards[0].as_str(), &stage, "pass", Some("Exact review"), &[])
        .await?;
    settle_provider(&orch, &thread)?;
    if replace {
        board
            .run_planned_check(cards[1].as_str(), "CHK-EXACT", None)
            .await?;
    } else {
        std::fs::write(
            check_root.join("README.md"),
            "Verification checkout changed",
        )?;
    }
    board.process_execution_objectives().await;
    let blocked = board.get_execution_objective("independent-check")?;
    assert_eq!(
        blocked.status,
        legion_contracts::workflow_board::objective::ExecutionObjectiveStatus::Blocked,
        "{:?}",
        blocked.blocker
    );
    assert!(blocked.review.ok_or("gate")?.review_id.is_none());
    Ok(())
}
