#![forbid(unsafe_code)]
#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use legion_contracts::{ids::WorkflowCardId, workflow_board::WorkflowCardDetail};
use legion_orchestrator::{Orchestrator, outbox::OutboxWorkerOptions};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_server_runtime::{ProjectWorkflowBoardService, RuntimeOutboxExecutor};
use serde_json::json;
use workflow_board_m2_support::{TestResult, replay_model, setup_m2_board};

#[tokio::test]
async fn explicit_fixed_qualification_requires_real_fresh_check_and_independent_review()
-> TestResult {
    let (_tmp, orchestrator, board, root) = setup_m2_board()?;
    let root = std::path::Path::new(&root);
    std::fs::write(root.join("product.json"), "{\"version\":0}")?;
    std::fs::write(
        root.join("repair-check.cjs"),
        "const p=require('./product.json');if(p.version!==1)process.exit(1);",
    )?;
    let mut task = m3_support::m3_task("repair", vec!["product.json"], vec![], &[]);
    task.testing_method =
        legion_contracts::workflow_board::WorkflowBoardTaskTestingMethod::ExistingChecks;
    task.verification_commands = Some(vec![vec!["node".into(), "repair-check.cjs".into()]]);
    let (card, revision) = Box::pin(m3_support::setup_approved_m3_card(
        &board,
        Some(legion_contracts::orchestration::WorkspaceStrategy::Root { branch: None }),
        vec![task],
        vec![serde_json::from_value(
            json!({"id":"repair-check","ownerTaskId":"repair",
            "argv":["node","repair-check.cjs"],"criterionId":"AC-01","description":"exit code 0"}),
        )?],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"automated",
            "checkIds":["repair-check"]}),
        )?],
    ))
    .await?;
    let execution = board
        .start_stage(&serde_json::from_value(json!({"cardId":card,
        "expectedRevision":revision,"stage":"execute","taskId":"repair",
        "modelSelection":replay_model(),"runtimeMode":"full-access","interactionMode":"default",
        "workspaceStrategy":{"type":"root"}}))?)
        .await?;
    let red = board
        .run_planned_check(card.as_str(), "repair-check", Some(execution.revision))
        .await?;
    assert_eq!(red.check_receipts[0].exit_code, Some(1));
    drain(&orchestrator, &board).await?;
    let current = detail(&board, &card)?;
    let first = Box::pin(review(&board, &card, current.summary.revision, true)).await?;
    drain(&orchestrator, &board).await?;
    std::fs::write(root.join("product.json"), "{\"version\":1}")?;
    let current = detail(&board, &card)?;
    let green = board
        .run_planned_check(
            card.as_str(),
            "repair-check",
            Some(current.summary.revision),
        )
        .await?;
    let passed = green
        .check_receipts
        .iter()
        .find(|r| r.exit_code == Some(0))
        .ok_or("passed Check")?;
    let check_id = passed.id.clone().ok_or("Check receipt ID")?;
    let second = Box::pin(review(&board, &card, green.summary.revision, false)).await?;
    assert_ne!(first, second);
    drain(&orchestrator, &board).await?;
    Box::pin(qualify(
        &orchestrator,
        &board,
        &card,
        &first,
        &second,
        &check_id,
        "exact-fixed",
    ))
    .await?;
    let get = serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card}))?;
    std::fs::write(root.join("product.json"), "{\"version\":2}")?;
    let changed = board.get_review_remediation(&get).await?;
    assert_ne!(changed.obligations[0].status, "qualified");
    std::fs::write(root.join("product.json"), "{\"version\":1}")?;
    let restored = board.get_review_remediation(&get).await?;
    assert_ne!(restored.obligations[0].status, "qualified");
    Box::pin(recollect_after_drift(
        &orchestrator,
        &board,
        &card,
        root,
        &first,
        &second,
        &check_id,
    ))
    .await?;
    Ok(())
}

async fn recollect_after_drift(
    orchestrator: &std::sync::Arc<Orchestrator>,
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    root: &std::path::Path,
    origin_review: &str,
    prior_review: &str,
    prior_check: &str,
) -> TestResult {
    let current = detail(board, card)?;
    let fresh = board
        .run_planned_check(
            card.as_str(),
            "repair-check",
            Some(current.summary.revision),
        )
        .await?;
    let check = fresh
        .check_receipts
        .iter()
        .find(|r| r.exit_code == Some(0))
        .and_then(|r| r.id.as_deref())
        .ok_or("fresh passing Check")?;
    assert_ne!(check, prior_check);
    let source = std::fs::read(root.join("product.json"))?;
    let verification = Box::pin(review(board, card, fresh.summary.revision, false)).await?;
    assert_ne!(verification, origin_review);
    assert_ne!(verification, prior_review);
    drain(orchestrator, board).await?;
    assert_eq!(std::fs::read(root.join("product.json"))?, source);
    Box::pin(qualify(
        orchestrator,
        board,
        card,
        origin_review,
        &verification,
        check,
        "exact-fixed-after-drift",
    ))
    .await?;
    let current = board
        .get_review_remediation(&serde_json::from_value(
            json!({"projectId":"proj-board-1","cardId":card}),
        )?)
        .await?;
    let evidence = current.obligations[0]
        .qualification
        .as_ref()
        .ok_or("current qualification")?;
    assert_eq!(evidence.check_receipt_ids, vec![check]);
    assert_eq!(
        evidence.verification_review_id.as_deref(),
        Some(verification.as_str())
    );
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    let old:(i64,String,String)=conn.query_row("SELECT invalidated,json_extract(record_json,'$.qualification.verificationReviewId'),json_extract(record_json,'$.qualification.checkReceiptIds[0]') FROM workflow_board_review_remediation_qualifications WHERE card_id=?1 AND command_id='exact-fixed'",[card.as_str()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    assert_eq!(old, (1, prior_review.into(), prior_check.into()));
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM workflow_board_review_remediation_qualifications WHERE card_id=?1",[card.as_str()],|r|r.get::<_,i64>(0))?,2);
    eprintln!(
        "T34_NATIVE_RECOLLECTION freshCheck=true freshIndependentReview=true oldQualificationInvalidated=true currentFindingQualified=true readOnlyReview=advisory"
    );
    Ok(())
}

fn detail(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
    Ok(board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?)
}

async fn drain(
    orchestrator: &std::sync::Arc<Orchestrator>,
    board: &ProjectWorkflowBoardService,
) -> TestResult {
    orchestrator
        .manual_outbox_worker(
            RuntimeOutboxExecutor::new(orchestrator.clone()),
            OutboxWorkerOptions {
                worker_id: "remediation-proof".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        )
        .drain()
        .await?;
    board.process_settled_turns().await;
    Ok(())
}

async fn review(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    revision: u64,
    findings: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    let launch=board.start_stage(&serde_json::from_value(json!({"cardId":card,
        "expectedRevision":revision,"stage":"review","modelSelection":replay_model(),
        "runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    let assurance = launch
        .effective_assurance
        .as_ref()
        .ok_or("resolved Review assurance")?;
    let restriction=assurance.controls.iter().find(|control|control.control==legion_contracts::workflow_board::WorkflowBoardAssuranceControlKind::ReadOnlyReview).ok_or("Review write restriction")?;
    assert_eq!(
        restriction.assurance,
        legion_contracts::workflow_board::WorkflowBoardAssuranceLevel::Advisory
    );
    assert!(
        restriction
            .limitations
            .iter()
            .any(|limitation| limitation.contains("does not prevent writes"))
    );
    let rows = if findings {
        vec![(
            "version-finding".into(),
            "major".into(),
            Some("AC-01".into()),
            Some("product.json".into()),
            Some(1),
            "Declared version must equal one".into(),
        )]
    } else {
        vec![]
    };
    board
        .record_review_from_stage(
            card.as_str(),
            launch.stage_run_id.as_str(),
            if findings { "findings" } else { "pass" },
            Some("Independent controlled review inspected product.json"),
            &rows,
        )
        .await?;
    let current = detail(board, card)?;
    let report = current.review_report.ok_or("review receipt")?;
    assert_eq!(
        report.stage_run_id.as_deref(),
        Some(launch.stage_run_id.as_str())
    );
    Ok(report.review_id)
}

async fn qualify(
    orchestrator: &std::sync::Arc<Orchestrator>,
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    first: &str,
    second: &str,
    check: &str,
    command: &str,
) -> TestResult {
    let actor = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("remediation-owner"),
        )?
    };
    let principal = DecisionPrincipal {
        subject: &actor.subject,
        session: &actor.session_id,
    };
    let get = serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card}))?;
    let before = board.get_review_remediation(&get).await?;
    assert_eq!(before.obligations.len(), 1);
    assert_ne!(before.obligations[0].status, "qualified");
    let mut input: legion_contracts::workflow_board::WorkflowBoardQualifyReviewFindingInput =
        serde_json::from_value(json!({
        "projectId":"proj-board-1","cardId":card,"expectedRevision":before.card_revision,
        "commandId":command,"expectedSubjectDigest":before.subject_digest,"findingId":"version-finding",
        "disposition":"fixed","reason":"Actual Check passed version one; independent Review inspected that exact source",
        "scope":"Current AC-01 version behavior","owner":null,"verificationReviewId":first,"checkReceiptIds":[check]}))?;
    board
        .qualify_review_finding(&input, principal)
        .await
        .expect_err("original Review cannot verify its own repair");
    input.verification_review_id = Some(second.into());
    let result = board.qualify_review_finding(&input, principal).await?;
    assert_eq!(result.snapshot.obligations[0].status, "qualified");
    let replay = board.qualify_review_finding(&input, principal).await?;
    assert_eq!(result.qualification_id, replay.qualification_id);
    let current = detail(board, card)?;
    assert!(
        !current
            .ship_readiness
            .as_ref()
            .ok_or("Ship readiness")?
            .blockers
            .iter()
            .any(|b| b.pointer.target_id.as_deref() == Some("version-finding"))
    );
    Ok(())
}
