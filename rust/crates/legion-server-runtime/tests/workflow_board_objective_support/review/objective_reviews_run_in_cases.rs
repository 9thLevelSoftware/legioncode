use super::*;

#[tokio::test]
async fn objective_reviews_run_in_authored_order_without_reusing_attempts() -> TestResult {
    for scenario in ["complete", "budget", "priorDrift"] {
        Box::pin(prove_ordered_reviews(scenario)).await?;
    }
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
    super::super::settle_fixture(&orch, card.as_str())?;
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
        .start_stage(&super::super::manual_input(&orch, &alias, "TSK-ALIAS")?)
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
        .start_stage(&super::super::manual_input(&orch, &alias, "TSK-ALIAS")?)
        .await?;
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

#[tokio::test]
async fn objective_review_revalidates_exact_check_on_an_independent_checkout() -> TestResult {
    for replace in [false, true] {
        Box::pin(prove_review_check_binding(replace)).await?;
    }
    Ok(())
}
