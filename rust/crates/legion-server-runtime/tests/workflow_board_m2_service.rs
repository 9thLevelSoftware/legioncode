#![forbid(unsafe_code)]
//! M2 `ProjectWorkflowBoardService` tests: brownfield brief intake, `.git` rejection, wireframes,
//! resumable guided exploration, bounded challenge synthesis, and non-UI fallback / `startStage("spec")`.

#[path = "workflow_board_m2_service/decision_graph_service_journals_cases.rs"]
mod decision_graph_service_journals_cases;
#[path = "workflow_board_m2_service/draft_authority_cases.rs"]
mod draft_authority_cases;
#[path = "workflow_board_m2_service/m2_non_ui_wireframes_cases.rs"]
mod m2_non_ui_wireframes_cases;

#[path = "workflow_board_m2_support/spec_helpers.rs"]
mod spec_helpers;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::path::Path;

use legion_contracts::ids::ProjectId;
use legion_contracts::orchestration::PatchValue;
use legion_contracts::policy::RuntimeMode;
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardApprovalStatus, WorkflowBoardApproveSpecInput,
    WorkflowBoardAssistanceMode, WorkflowBoardChallengeConcernResponse,
    WorkflowBoardChallengeDisposition, WorkflowBoardChallengeStatus,
    WorkflowBoardChallengeStepAction, WorkflowBoardChallengeStepAnswers,
    WorkflowBoardChallengeStepInput, WorkflowBoardCreateCardInput, WorkflowBoardExploreStepAction,
    WorkflowBoardExploreStepInput, WorkflowBoardGetCardInput, WorkflowBoardIntakeGoal,
    WorkflowBoardRequestErrorCode, WorkflowBoardSpecSourceType, WorkflowBoardStageRunStage,
    WorkflowBoardStartStageInput, WorkflowBoardUpdateSpecInput,
};
use spec_helpers::{ch_step_req, concern, run_challenge_synthesis, run_explore_pause_resume};
use workflow_board_m2_support::{TestResult, reopen_m2_board, replay_model, setup_m2_board};

fn assert_valid_spec_approval(status: WorkflowBoardApprovalStatus) {
    assert_eq!(status, WorkflowBoardApprovalStatus::Valid);
}

fn assert_git_brief_path_refused(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
) -> TestResult {
    let error = board
        .create_card(&WorkflowBoardCreateCardInput {
            project_id: ProjectId::new("proj-board-1")?,
            title: "Bad Git Path".to_owned(),
            brief: Some("Should fail".to_owned()),
            brief_path: Some(".git/config".to_owned()),
            input_paths: None,
            intake_goal: None,
            wireframes_enabled: None,
            wireframes_index: PatchValue::Absent,
            source_type: Some(WorkflowBoardSpecSourceType::File),
            assistance_mode: Some(WorkflowBoardAssistanceMode::Guided),
            workspace_strategy: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
        })
        .expect_err("must reject .git briefPath");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InvalidArtifactKey
    );
    Ok(())
}

fn assert_observed_package_manifest(
    analysis: Option<&legion_contracts::workflow_board::WorkflowBoardSpecIntakeAnalysis>,
) -> TestResult {
    let analysis = analysis.ok_or("missing intake analysis")?;
    let manifest = analysis
        .observed_sources
        .iter()
        .find(|source| source.path == "package.json")
        .ok_or("missing observed package manifest")?;
    assert_eq!(manifest.entry_points, ["build", "test"]);
    assert!(manifest.digest.starts_with("sha256:"));
    assert_ne!(analysis.unexamined_scope.as_slice(), &[] as &[String]);
    Ok(())
}

fn assert_partial_metadata(
    partial: &legion_contracts::workflow_board::WorkflowBoardChallengeStepResult,
) {
    assert_eq!(partial.concerns.len(), 2);
    assert_eq!(partial.concerns[0].summary, "Original summary 1");
    assert_eq!(
        partial.concerns[0].why_matters.as_deref(),
        Some("Matters 1")
    );
    assert_eq!(partial.concerns[0].evidence.as_deref(), Some("README.md"));
    assert_eq!(partial.concerns[0].assumption.as_deref(), Some("Assume 1"));
    assert_eq!(
        partial.concerns[0].answer.as_deref(),
        Some("Human answer 1")
    );
    assert_eq!(partial.concerns[1].id, "CON-2");
    assert_eq!(partial.concerns[1].summary, "Original summary 2");
    assert_eq!(
        partial.concerns[1].disposition,
        WorkflowBoardChallengeDisposition::Unresolved
    );
    assert_eq!(
        partial.challenge_receipt.status,
        WorkflowBoardChallengeStatus::InProgress
    );
}

async fn assert_partial_gates(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    rev: u64,
) {
    let unknown_err = ch_step_req(
        board,
        cid,
        rev,
        WorkflowBoardChallengeStepAction::Resolve,
        None,
        Some(WorkflowBoardChallengeStepAnswers::Responses(vec![
            WorkflowBoardChallengeConcernResponse {
                concern_id: "CON-999".to_owned(),
                disposition: WorkflowBoardChallengeDisposition::Accept,
                response: None,
                reason: None,
            },
        ])),
    )
    .await
    .expect_err("unknown concernId must fail");
    assert_eq!(
        unknown_err.code,
        WorkflowBoardRequestErrorCode::InvalidInput
    );

    let complete_err = ch_step_req(
        board,
        cid,
        rev,
        WorkflowBoardChallengeStepAction::Complete,
        None,
        None,
    )
    .await
    .expect_err("omitted CON-2 must block complete");
    assert_eq!(
        complete_err.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );

    assert_challenge_approval_blocked(board, cid, rev).await;
}

async fn assert_challenge_approval_blocked(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    rev: u64,
) {
    let approve_err = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: cid.clone(),
                expected_revision: rev,
                expected_digest: None,
            },
            "client",
        )
        .await
        .expect_err("an unanswered concern must block approveSpec");
    assert_eq!(
        approve_err.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );
}

async fn assert_synthesis_budget_holds(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card_id: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> Result<u64, Box<dyn std::error::Error>> {
    let synthesized = ch_step_req(
        board,
        card_id,
        revision,
        WorkflowBoardChallengeStepAction::Synthesize,
        None,
        None,
    )
    .await?;
    assert_challenge_approval_blocked(board, card_id, synthesized.revision).await;
    assert_partial_metadata(&synthesized);
    assert_eq!(synthesized.challenge_receipt.synthesis_count, 1);
    assert_eq!(
        synthesized.challenge_receipt.diff_summary.as_deref(),
        Some("Synthesized 2 concern(s) preserving verbatim operator answers.")
    );
    let exhausted = ch_step_req(
        board,
        card_id,
        synthesized.revision,
        WorkflowBoardChallengeStepAction::Synthesize,
        None,
        None,
    )
    .await
    .expect_err("the synthesis budget must stop further attempts");
    assert_eq!(
        exhausted.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );
    Ok(synthesized.revision)
}

async fn assert_legacy_synthesis_remains_open(
    state_dir: &Path,
    card_id: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    let (_orchestrator, board) = reopen_m2_board(state_dir)?;
    let restored = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: Some(ProjectId::new("proj-board-1")?),
    })?;
    let challenge = restored.challenge_receipt.ok_or("missing challenge")?;
    assert_eq!(challenge.status, WorkflowBoardChallengeStatus::InProgress);
    assert_eq!(challenge.synthesis_count, 1);
    assert_eq!(
        challenge.concerns[0].answer.as_deref(),
        Some("Human answer 1")
    );
    assert_eq!(
        challenge.concerns[1].disposition,
        WorkflowBoardChallengeDisposition::Unresolved
    );
    assert_eq!(restored.summary.revision, revision);
    assert!(restored.spec_approval.is_none());
    assert_challenge_approval_blocked(&board, card_id, revision).await;
    let resolved = ch_step_req(
        &board,
        card_id,
        revision,
        WorkflowBoardChallengeStepAction::Resolve,
        None,
        Some(WorkflowBoardChallengeStepAnswers::Responses(vec![
            WorkflowBoardChallengeConcernResponse {
                concern_id: "CON-2".to_owned(),
                disposition: WorkflowBoardChallengeDisposition::Answer,
                response: Some("The operator confirmed the remaining concern".to_owned()),
                reason: None,
            },
        ])),
    )
    .await?;
    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: card_id.clone(),
                expected_revision: resolved.revision,
                expected_digest: restored.spec.spec_digest,
            },
            "client",
        )
        .await?;
    assert_valid_spec_approval(approved.spec_approval.status);
    Ok(())
}
