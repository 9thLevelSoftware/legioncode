#![forbid(unsafe_code)]
//! M3 planned `argv` check runner, credential scrubbing, snapshot digest binding & auto-staleness,
//! `.legion/workflows/` exclusion, `getCardDiff`, and interrupted-action recovery tests.

#[path = "workflow_board_m3_checks_diff_tests/immutable_candidate_check_binds_cases.rs"]
mod immutable_candidate_check_binds_cases;
#[path = "workflow_board_m3_checks_diff_tests/line_ending_diff_cases.rs"]
mod line_ending_diff_cases;
#[path = "workflow_board_m3_checks_diff_tests/planned_argv_checks_scrub_cases.rs"]
mod planned_argv_checks_scrub_cases;
#[path = "workflow_board_m3_checks_diff_tests/planned_check_captures_empty_cases.rs"]
mod planned_check_captures_empty_cases;

#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m3_support/preventive.rs"]
mod preventive;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::io::Write as _;
use std::path::Path;

use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardAmendmentTargetStage,
    WorkflowBoardApproveDeliveryInput, WorkflowBoardCheckStatus, WorkflowBoardEvidenceMethod,
    WorkflowBoardGetCardDiffInput, WorkflowBoardGetCardInput, WorkflowBoardPauseCardInput,
    WorkflowBoardPlannedCheck, WorkflowBoardProposeAmendmentInput, WorkflowBoardRequestErrorCode,
    WorkflowBoardResumeCardInput, WorkflowBoardRetryStepInput, WorkflowBoardRetryStepKind,
    WorkflowBoardStageRunStage, WorkflowBoardStartStageInput,
};
use legion_persistence::workflow_board_repo::record_external_action;
use legion_persistence::workflow_board_repo::types_m3::RecordExternalActionInput;
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[cfg(target_os = "linux")]
fn assert_copied_receipt<'a>(
    detail: &'a legion_contracts::workflow_board::WorkflowCardDetail,
    digest: &str,
) -> Result<
    &'a legion_contracts::workflow_board::WorkflowBoardPlannedCheckReceipt,
    Box<dyn std::error::Error>,
> {
    let receipt = &detail.check_receipts[0];
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    let proof = receipt
        .immutable_input
        .as_ref()
        .ok_or("missing copied-input proof")?;
    assert_eq!(proof.path, "probe.py");
    assert_eq!(proof.digest, digest);
    assert!(
        receipt
            .stdout_excerpt
            .as_deref()
            .is_some_and(|text| text.contains("COPIED_CHECK_OK"))
    );
    Ok(receipt)
}

async fn setup_source_capture_card(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    program: &str,
) -> Result<(legion_contracts::ids::WorkflowCardId, u64), Box<dyn std::error::Error>> {
    Box::pin(setup_approved_m3_card(
        board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["README.md"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "chk-source".to_owned(),
            argv: vec![
                program.to_owned(),
                "-e".to_owned(),
                "process.exit(0)".to_owned(),
            ],
            criterion_id: Some("AC-01".to_owned()),
            description: None,
        }],
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["chk-source".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await
}

fn assert_source_capture_persisted(
    orch: &legion_orchestrator::Orchestrator,
    card_id: &str,
    receipt_id: &str,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    let evidence: String = conn.query_row(
        "SELECT status FROM workflow_board_ac_evidence WHERE card_id = ?1",
        [card_id],
        |row| row.get(0),
    )?;
    assert_eq!(evidence, "stale");
    let digest: String = conn.query_row(
        "SELECT source_digest FROM workflow_board_check_source_captures WHERE receipt_id = ?1",
        [receipt_id],
        |row| row.get(0),
    )?;
    assert!(digest.starts_with("sha256:"));
    Ok(())
}

async fn verify_journal_resume_and_missing_retry_errors(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    active_rev: u64,
) -> TestResult {
    let paused2 = board
        .pause_card(&WorkflowBoardPauseCardInput {
            card_id: cid.clone(),
            expected_revision: active_rev,
            reason: Some("Test incomplete write journal".to_owned()),
        })
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "INSERT INTO workflow_board_write_journal (id, card_id, target_path, operation, status, created_at, updated_at)
             VALUES ('j-inc-1', ?1, 'notes.md', 'write', 'pending', '2026-11-24T12:00:00Z', '2026-11-24T12:00:00Z')",
            [cid.as_str()],
        )?;
    }
    let blocked_journal_resume = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: cid.clone(),
            expected_revision: paused2.revision,
            reconcile_interrupted: Some(false),
            note: None,
        })
        .await
        .expect_err("incomplete write journal must block resumeCard");
    assert_eq!(
        blocked_journal_resume.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );
    let resumed2 = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: cid.clone(),
            expected_revision: paused2.revision,
            reconcile_interrupted: Some(true),
            note: Some("Reconcile journal".to_owned()),
        })
        .await?;
    assert_eq!(resumed2.reconciled_count, 1);

    for (kind, target) in [
        (WorkflowBoardRetryStepKind::Check, "missing-chk"),
        (WorkflowBoardRetryStepKind::Task, "missing-task"),
    ] {
        let missing_err = board
            .retry_step(&WorkflowBoardRetryStepInput {
                complete_without_changes: None,
                change_disposition: None,
                card_id: cid.clone(),
                expected_revision: resumed2.revision,
                step_kind: kind,
                target_id: Some(target.to_owned()),
                reason: Some("Missing target".to_owned()),
            })
            .await
            .expect_err("missing retry target must fail with InvalidInput");
        assert_eq!(
            missing_err.code,
            WorkflowBoardRequestErrorCode::InvalidInput
        );
    }
    Ok(())
}
