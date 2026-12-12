#![forbid(unsafe_code)]
#[path = "workflow_board_objective_tests/cancelled_objective_does_not_cases.rs"]
mod cancelled_objective_does_not_cases;
#[path = "workflow_board_objective_tests/objective_waits_for_current_cases.rs"]
mod objective_waits_for_current_cases;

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
