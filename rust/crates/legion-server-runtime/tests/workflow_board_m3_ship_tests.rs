#![forbid(unsafe_code)]
//! M3 Pause/Resume, fresh-thread independent Review, human `resolveFinding`,
//! `recordManualAcceptance`, and client-only zero-auto-commit `approveDelivery` tests.

#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::path::Path;
use std::process::Command as StdCommand;

use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardApproveDeliveryInput, WorkflowBoardCardStatus,
    WorkflowBoardDeliveryReceiptStatus, WorkflowBoardDeliveryStatus, WorkflowBoardEvidenceMethod,
    WorkflowBoardFindingResolveDisposition, WorkflowBoardGetCardInput,
    WorkflowBoardManualAcceptanceVerdict, WorkflowBoardPauseCardInput,
    WorkflowBoardRecordManualAcceptanceInput, WorkflowBoardRequestErrorCode,
    WorkflowBoardResolveFindingInput, WorkflowBoardResumeCardInput, WorkflowBoardStage,
    WorkflowBoardStageRunStage, WorkflowBoardStartStageInput,
};
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

fn git_head(dir: &Path) -> String {
    let out = StdCommand::new("git")
        .current_dir(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test]
async fn pause_resume_fresh_thread_review_and_client_only_ship_without_autocommit() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let head_before = git_head(repo_dir);

    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Inspect output".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        Vec::new(),
        acs,
    ))
    .await?;

    // Pause and resume during Execute.
    let paused = board
        .pause_card(&WorkflowBoardPauseCardInput {
            card_id: cid.clone(),
            expected_revision: rev,
            reason: Some("Operator pause".to_owned()),
        })
        .await?;
    assert_eq!(paused.status, WorkflowBoardCardStatus::Paused);
    let resumed = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: cid.clone(),
            expected_revision: paused.revision,
            reconcile_interrupted: None,
            note: Some("Continue".to_owned()),
        })
        .await?;
    assert_eq!(resumed.status, WorkflowBoardCardStatus::Active);

    // Execute TSK-1 on thread A.
    let exec_start = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: resumed.revision,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: Some("TSK-1".to_owned()),
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    fs::create_dir_all(repo_dir.join("src"))?;
    fs::write(repo_dir.join("src/a.txt"), "feature implemented\n")?;
    let exec_done = board
        .complete_task_from_stage(
            cid.as_str(),
            exec_start.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;

    let rev_recorded = Box::pin(settle_independent_review(
        &board,
        &cid,
        exec_done.summary.revision,
        &exec_start.thread_id,
    ))
    .await?;
    Box::pin(verify_ship_gates_and_approve_delivery(
        &orch,
        &board,
        &cid,
        &rev_recorded,
        repo_dir,
        &head_before,
    ))
    .await
}

async fn settle_independent_review(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    expected_revision: u64,
    execute_thread: &legion_contracts::ids::ThreadId,
) -> Result<legion_contracts::workflow_board::WorkflowCardDetail, Box<dyn std::error::Error>> {
    let rev_start = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision,
            stage: WorkflowBoardStageRunStage::Review,
            task_id: None,
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    assert_ne!(&rev_start.thread_id, execute_thread);

    let (rev_recorded, verdict) = board
        .record_review_from_stage(
            cid.as_str(),
            rev_start.stage_run_id.as_str(),
            "findings",
            Some("One finding"),
            &[(
                "f-1".to_owned(),
                "minor".to_owned(),
                Some("AC-01".to_owned()),
                Some("src/a.txt".to_owned()),
                Some(1),
                "Verify manually".to_owned(),
            )],
        )
        .await?;
    assert_eq!(verdict, "findings");
    let duplicate = board
        .record_review_from_stage(
            cid.as_str(),
            rev_start.stage_run_id.as_str(),
            "pass",
            None,
            &[],
        )
        .await
        .expect_err("a second report must not replace a settled Review from the same attempt");
    assert_eq!(
        duplicate.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    Ok(rev_recorded)
}

async fn verify_ship_gates_and_approve_delivery(
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    rev_recorded: &legion_contracts::workflow_board::WorkflowCardDetail,
    repo_dir: &Path,
    head_before: &str,
) -> TestResult {
    let readiness_blocked = rev_recorded
        .ship_readiness
        .as_ref()
        .ok_or("missing ship_readiness")?;
    assert!(!readiness_blocked.ready);
    assert!(
        readiness_blocked
            .blockers
            .iter()
            .any(|b| b.pointer.tab == "review")
    );

    // Non-client caller is refused on resolveFinding, recordManualAcceptance, and approveDelivery.
    let agent_res_err = board
        .resolve_finding(
            &WorkflowBoardResolveFindingInput {
                card_id: cid.clone(),
                expected_revision: rev_recorded.summary.revision,
                review_id: None,
                finding_id: "f-1".to_owned(),
                disposition: WorkflowBoardFindingResolveDisposition::AcceptRisk,
                reason: Some("Agent trying to self-approve".to_owned()),
            },
            "thread:thr-agent",
        )
        .await
        .expect_err("agent must not resolve finding");
    assert_eq!(
        agent_res_err.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );

    assert_invalid_finding_and_review_id(board, cid, rev_recorded.summary.revision).await?;

    let resolved = qualify_native_risk(orch, board, cid).await?;

    assert_unknown_ac_rejected(board, cid, resolved).await?;
    let card_file = repo_dir
        .join(".legion/workflows")
        .join(cid.as_str())
        .join("card.json");
    let saved_card = fs::read(&card_file)?;
    fs::remove_file(&card_file)?;
    fs::create_dir(&card_file)?;
    let blocked = board.record_manual_acceptance(&serde_json::from_value(serde_json::json!({
        "cardId":cid,"expectedRevision":resolved,"criterionId":"AC-01","verdict":"pass","note":"Check failed file staging"
    }))?, "client").await;
    assert!(
        blocked.is_err(),
        "file staging must fail before the observation commits"
    );
    let revision: i64 = orch.sink().db().lock().map_err(|_| "db lock")?.query_row(
        "SELECT revision FROM workflow_board_cards WHERE card_id=?1",
        [cid.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(
        revision,
        i64::try_from(resolved)?,
        "failed staging must roll back the observation"
    );
    fs::remove_dir(&card_file)?;
    fs::write(&card_file, saved_card)?;
    #[cfg(windows)]
    let resolved = verify_ship_publication_recovery(orch, board, cid, resolved, &card_file).await?;

    let accepted = board
        .record_manual_acceptance(
            &WorkflowBoardRecordManualAcceptanceInput {
                expected_procedure_digest: None,
                boundary: None,
                applicability_observation: None,
                card_id: cid.clone(),
                expected_revision: resolved,
                criterion_id: "AC-01".to_owned(),
                verdict: WorkflowBoardManualAcceptanceVerdict::Pass,
                note: Some("Verified output".to_owned()),
                evidence_ref: None,
                evidence_digest: None,
                expected_product_snapshot_digest: None,
            },
            "client",
        )
        .await?;
    assert!(accepted.ship_readiness.ready);
    let accepted = Box::pin(rerecord_acceptance_after_source_drift(
        orch, board, cid, repo_dir, accepted,
    ))
    .await?;

    let session = issue_delivery_approval_session(orch)?;
    let delivered = board
        .approve_delivery_authenticated(
            &WorkflowBoardApproveDeliveryInput {
                card_id: cid.clone(),
                expected_revision: accepted.revision,
                expected_product_snapshot_digest: None,
                note: Some("Ready to ship".to_owned()),
            },
            "delivery-reviewer",
            &session,
        )
        .await?;
    assert_eq!(delivered.status, WorkflowBoardCardStatus::Completed);
    assert_eq!(delivered.delivery_approval.approved_by, "delivery-reviewer");
    assert_eq!(
        delivered.delivery_approval.approved_session.as_deref(),
        Some(session.as_str())
    );
    assert_eq!(
        delivered.delivery_status,
        WorkflowBoardDeliveryStatus::Shipped
    );
    assert_eq!(delivered.card.summary.stage, WorkflowBoardStage::Ship);
    assert_eq!(
        git_head(repo_dir),
        head_before,
        "approveDelivery must NEVER auto-commit"
    );
    assert_invalidated_delivery_is_blocked(orch, board, &delivered.card)
}

fn issue_delivery_approval_session(
    orch: &legion_orchestrator::Orchestrator,
) -> Result<String, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        &conn,
        legion_persistence::auth_mutations::IssueSessionInput {
            subject: Some("delivery-reviewer".into()),
            scopes: vec!["orchestration:operate".into()],
            ..Default::default()
        },
    )?
    .session_id)
}

async fn qualify_native_risk(
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
) -> Result<u64, Box<dyn std::error::Error>> {
    orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "native-risk-qualification".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    )
    .drain()
    .await?;
    board.process_settled_turns().await;
    let session = issue_delivery_approval_session(orch)?;
    let current = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let subject = board
        .get_review_remediation(&serde_json::from_value(serde_json::json!({
        "projectId":current.summary.project_id,"cardId":cid}))?)
        .await?;
    let input = serde_json::from_value(serde_json::json!({
        "projectId":current.summary.project_id,"cardId":cid,"expectedRevision":subject.card_revision,
        "expectedSubjectDigest":subject.subject_digest,"commandId":format!("risk-{}",subject.card_revision),
        "findingId":"f-1","disposition":"acceptRisk","reason":"Operator explicitly accepts current exact source concern",
        "scope":"AC-01 manual output and current accepted source","owner":null,"verificationReviewId":null,
        "checkReceiptIds":[]}))?;
    let result = board
        .qualify_review_finding(
            &input,
            legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
                subject: "delivery-reviewer",
                session: &session,
            },
        )
        .await?;
    Ok(result.snapshot.card_revision)
}

async fn rerecord_acceptance_after_source_drift(
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    repo_dir: &Path,
    accepted: legion_contracts::workflow_board::WorkflowBoardRecordManualAcceptanceResult,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardRecordManualAcceptanceResult,
    Box<dyn std::error::Error>,
> {
    let status = StdCommand::new("git")
        .current_dir(repo_dir)
        .args(["update-index", "--assume-unchanged", "README.md"])
        .status()?;
    assert!(status.success());
    fs::write(
        repo_dir.join("README.md"),
        "changed outside the index diff\n",
    )?;
    let request = WorkflowBoardRecordManualAcceptanceInput {
        expected_procedure_digest: None,
        boundary: None,
        applicability_observation: None,
        card_id: cid.clone(),
        expected_revision: accepted.revision,
        criterion_id: "AC-01".to_owned(),
        verdict: WorkflowBoardManualAcceptanceVerdict::Pass,
        note: Some("Verified output before the edit".to_owned()),
        evidence_ref: None,
        evidence_digest: None,
        expected_product_snapshot_digest: accepted.ship_readiness.product_snapshot_digest.clone(),
    };
    for code in [
        WorkflowBoardRequestErrorCode::ExternalEditDetected,
        WorkflowBoardRequestErrorCode::RevisionConflict,
    ] {
        let error = board
            .record_manual_acceptance(&request, "client")
            .await
            .expect_err("source drift must refuse a stale observation and its retry");
        assert_eq!(error.code, code);
    }
    let refreshed = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(refreshed.summary.revision, accepted.revision + 1);
    assert_eq!(
        refreshed.ac_observations[0].status,
        legion_contracts::workflow_board::WorkflowBoardAcEvidenceStatus::Stale
    );
    assert_eq!(
        refreshed
            .ship_readiness
            .as_ref()
            .expect("readiness")
            .product_snapshot_digest,
        request.expected_product_snapshot_digest
    );
    let review = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: refreshed.summary.revision,
            stage: WorkflowBoardStageRunStage::Review,
            task_id: None,
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    let (reviewed, verdict) = board
        .record_review_from_stage(
            cid.as_str(),
            review.stage_run_id.as_str(),
            "pass",
            None,
            &[],
        )
        .await?;
    assert_eq!(verdict, "pass");
    assert!(!reviewed.ship_readiness.as_ref().ok_or("readiness")?.ready);
    let revision = qualify_native_risk(orch, board, cid).await?;
    let accepted = board
        .record_manual_acceptance(
            &WorkflowBoardRecordManualAcceptanceInput {
                expected_procedure_digest: None,
                boundary: None,
                applicability_observation: None,
                expected_revision: revision,
                note: Some("Verified the new source".to_owned()),
                ..request
            },
            "client",
        )
        .await?;
    assert!(accepted.ship_readiness.ready);
    Ok(accepted)
}

fn assert_invalidated_delivery_is_blocked(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    accepted: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> TestResult {
    let summary = &accepted.summary;
    for stale_plan in [false, true] {
        {
            let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
            conn.execute(
                "UPDATE workflow_board_delivery_receipts SET status = ?2 WHERE card_id = ?1",
                rusqlite::params![
                    summary.card_id.as_str(),
                    if stale_plan { "shipped" } else { "stale" }
                ],
            )?;
            if stale_plan {
                conn.execute(
                    "UPDATE workflow_board_approvals SET status = 'stale' WHERE card_id = ?1 AND gate = 'plan'",
                    [summary.card_id.as_str()],
                )?;
            }
        }
        let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: summary.card_id.clone(),
            project_id: Some(summary.project_id.clone()),
        })?;
        let readiness = detail.ship_readiness.expect("acceptance readiness");
        assert_eq!(readiness.status, WorkflowBoardDeliveryStatus::Blocked);
        assert!(!readiness.ready);
        let receipt = detail
            .delivery_receipt
            .expect("historic acceptance receipt retained");
        assert_eq!(
            receipt.status,
            if stale_plan {
                WorkflowBoardDeliveryReceiptStatus::Shipped
            } else {
                WorkflowBoardDeliveryReceiptStatus::Stale
            }
        );
        assert_eq!(
            detail.summary.delivery_status,
            Some(WorkflowBoardDeliveryStatus::Blocked)
        );
        assert_eq!(detail.summary.status, WorkflowBoardCardStatus::Completed);
        let snapshot = board.get_board_snapshot(&summary.project_id)?;
        let projected = snapshot
            .cards
            .iter()
            .find(|card| card.card_id == summary.card_id)
            .ok_or("acceptance card missing from board")?;
        assert_eq!(
            projected.delivery_status,
            Some(WorkflowBoardDeliveryStatus::Blocked)
        );
        assert_eq!(projected.status, WorkflowBoardCardStatus::Completed);
    }
    Ok(())
}

async fn assert_invalid_finding_and_review_id(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    expected_revision: u64,
) -> TestResult {
    let unknown_finding_err = board
        .resolve_finding(
            &WorkflowBoardResolveFindingInput {
                card_id: cid.clone(),
                expected_revision,
                review_id: None,
                finding_id: "f-unknown".to_owned(),
                disposition: WorkflowBoardFindingResolveDisposition::Dismiss,
                reason: Some("Missing finding".to_owned()),
            },
            "client",
        )
        .await
        .expect_err("unknown finding_id must return InvalidInput");
    assert_eq!(
        unknown_finding_err.code,
        WorkflowBoardRequestErrorCode::InvalidInput
    );

    let mismatched_review_err = board
        .resolve_finding(
            &WorkflowBoardResolveFindingInput {
                card_id: cid.clone(),
                expected_revision,
                review_id: Some("wrong-review-id".to_owned()),
                finding_id: "f-1".to_owned(),
                disposition: WorkflowBoardFindingResolveDisposition::AcceptRisk,
                reason: Some("Wrong review run".to_owned()),
            },
            "client",
        )
        .await
        .expect_err("mismatched review_id must return InvalidInput");
    assert_eq!(
        mismatched_review_err.code,
        WorkflowBoardRequestErrorCode::InvalidInput
    );
    Ok(())
}

async fn assert_unknown_ac_rejected(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    expected_revision: u64,
) -> TestResult {
    let unknown_ac_err = board
        .record_manual_acceptance(
            &WorkflowBoardRecordManualAcceptanceInput {
                expected_procedure_digest: None,
                boundary: None,
                applicability_observation: None,
                card_id: cid.clone(),
                expected_revision,
                criterion_id: "AC-UNKNOWN".to_owned(),
                verdict: WorkflowBoardManualAcceptanceVerdict::Pass,
                note: Some("Unknown AC".to_owned()),
                evidence_ref: None,
                evidence_digest: None,
                expected_product_snapshot_digest: None,
            },
            "client",
        )
        .await
        .expect_err("unknown criterion_id must return InvalidInput");
    assert_eq!(
        unknown_ac_err.code,
        WorkflowBoardRequestErrorCode::InvalidInput
    );
    Ok(())
}

#[tokio::test]
async fn blocked_approve_delivery_does_not_return_plan_not_approved() -> TestResult {
    let (_tmp, _orch, board, _repo_str) = setup_m2_board()?;
    let checks = vec![
        legion_contracts::workflow_board::WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "CHK-01".to_owned(),
            argv: vec![
                "node".to_owned(),
                "-e".to_owned(),
                "process.exit(0)".to_owned(),
            ],
            criterion_id: Some("AC-01".to_owned()),
            description: Some("Planned check".to_owned()),
        },
    ];
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Automated,
        check_ids: Some(vec!["CHK-01".to_owned()]),
        command: None,
        procedure: None,
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        checks,
        acs,
    ))
    .await?;

    let err = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                card_id: cid,
                expected_revision: rev,
                expected_product_snapshot_digest: None,
                note: None,
            },
            "client",
        )
        .await
        .expect_err("delivery with missing Planned check CHK-01 must fail");
    assert_ne!(err.code, WorkflowBoardRequestErrorCode::PlanNotApproved);
    assert_ne!(err.code, WorkflowBoardRequestErrorCode::SpecNotApproved);
    assert_eq!(
        err.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    Ok(())
}

#[cfg(windows)]
async fn verify_ship_publication_recovery(
    orchestrator: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    path: &Path,
) -> Result<u64, Box<dyn std::error::Error>> {
    use std::os::windows::fs::OpenOptionsExt;
    let locked = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(3)
        .open(path)?;
    let error=board.record_manual_acceptance(&serde_json::from_value(serde_json::json!({
        "cardId":card,"expectedRevision":revision,"criterionId":"AC-01","verdict":"pass","note":"Inspect durable publication recovery"
    }))?,"client").await.expect_err("Windows sharing must block publication after staging");
    assert!(error.message.contains("publish staged workflow artifact"));
    drop(locked);
    let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
    let current: i64 = conn.query_row(
        "SELECT revision FROM workflow_board_cards WHERE card_id=?1",
        [card.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(current, i64::try_from(revision)? + 1);
    let report =
        legion_server_runtime::reconcile_incomplete_write_journal(&conn, "2026-12-12T00:00:00Z")?;
    assert_eq!(report.committed, 1);
    let pending:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_write_journal WHERE card_id=?1 AND status NOT IN ('committed','rolled_back')",[card.as_str()],|row|row.get(0))?;
    assert_eq!(pending, 0);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(path)?)?["revision"],
        current
    );
    Ok(u64::try_from(current)?)
}
