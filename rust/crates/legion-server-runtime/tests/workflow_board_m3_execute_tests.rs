#![forbid(unsafe_code)]
//! M3 Execute stage tests: worktree backfill & reuse, single-mutating task DAG enforcement,
//! post-turn `filesAllowed`/`filesForbidden` diff validation preserving unexpected edits,
//! and `proposeAmendment` / `retryStep` unblocking.

#[path = "workflow_board_m3_execute_tests/dirty_main_checkout_does_cases.rs"]
mod dirty_main_checkout_does_cases;
#[path = "workflow_board_m3_execute_tests/execute_worktree_backfill_dag_cases.rs"]
mod execute_worktree_backfill_dag_cases;
#[path = "workflow_board_m3_execute_tests/removed_worktree_keeps_history_cases.rs"]
mod removed_worktree_keeps_history_cases;
#[path = "workflow_board_m3_execute_tests/task_outcome_cases.rs"]
mod task_outcome_cases;

#[path = "workflow_board_m3_support/execute_remediation.rs"]
mod execute_remediation;
#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::path::Path;

use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardAmendmentTargetStage,
    WorkflowBoardApprovePlanInput, WorkflowBoardEvidenceMethod, WorkflowBoardFileContractStatus,
    WorkflowBoardGetArtifactInput, WorkflowBoardGetCardInput, WorkflowBoardPlannedCheck,
    WorkflowBoardProposeAmendmentInput, WorkflowBoardRequestErrorCode, WorkflowBoardRetryStepInput,
    WorkflowBoardRetryStepKind, WorkflowBoardStage, WorkflowBoardStageRunStage,
    WorkflowBoardStageRunStatus, WorkflowBoardStartStageInput, WorkflowBoardTaskStatus,
};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_server_runtime::RuntimeOutboxExecutor;
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[path = "workflow_board_m3_support/missing_workspace.rs"]
mod missing_workspace;
#[path = "workflow_board_m3_support/retirement.rs"]
mod retirement;
#[path = "workflow_board_m3_support/testing_order.rs"]
mod testing_order;

async fn prove_required_output_predicates(terminal: bool) -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/result.txt"), "existing result")?;
    let (card,mut revision)=Box::pin(setup_approved_m3_card(&board,None,vec![required_output_task()?],Vec::new(),vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect output behavior"}))?])).await?;
    refuse_unprepared_output_checkout(&board, &card, revision).await?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "required-output-predicates".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    for (attempt, result, expected) in [
        (0, "existing result", "unchanged"),
        (1, "", "empty"),
        (2, "changed result", "capture"),
        (3, "new result", "completed"),
    ] {
        if attempt == 3 {
            fs::remove_file(root.join("src/present.txt"))?;
        }
        let stage = board
            .start_stage(&required_output_execute_input(&card, revision)?)
            .await?;
        fs::write(root.join("src/result.txt"), result)?;
        fs::write(
            root.join("src/present.txt"),
            if attempt == 3 { "" } else { "present" },
        )?;
        if attempt == 2 {
            fs::write(
                root.join(".legion/workflows")
                    .join(card.as_str())
                    .join("baselines")
                    .join(format!("{}.json", stage.stage_run_id)),
                "{}",
            )?;
        }
        if terminal {
            worker.drain().await?;
            board.process_settled_turns().await;
        } else {
            board
                .complete_task_from_stage(
                    card.as_str(),
                    stage.stage_run_id.as_str(),
                    "TSK-1",
                    "completed",
                    None,
                )
                .await?;
        }
        let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: card.clone(),
            project_id: None,
        })?;
        let task = &detail.task_executions[0];
        if expected == "completed" {
            assert_eq!(task.status, WorkflowBoardTaskStatus::Completed);
            assert_required_output_evidence(
                &board,
                root,
                card.as_str(),
                stage.stage_run_id.as_str(),
            )?;
        } else {
            assert!(
                task.last_error
                    .as_deref()
                    .is_some_and(|message| message.contains(expected)),
                "expected {expected}: {:?}",
                task.last_error
            );
            assert_eq!(
                task.status,
                WorkflowBoardTaskStatus::Blocked,
                "{expected} terminal={terminal}"
            );
            revision = board
                .retry_step(&WorkflowBoardRetryStepInput {
                    complete_without_changes: None,
                    change_disposition: None,
                    card_id: card.clone(),
                    expected_revision: detail.summary.revision,
                    step_kind: WorkflowBoardRetryStepKind::Task,
                    target_id: Some("TSK-1".into()),
                    reason: None,
                })
                .await?
                .revision;
        }
    }
    Ok(())
}

fn required_output_task()
-> Result<legion_contracts::workflow_board::WorkflowBoardTaskContract, serde_json::Error> {
    let mut raw = serde_json::to_value(m3_task(
        "TSK-1",
        vec!["src/result.txt", "src/present.txt"],
        vec![],
        &[],
    ))?;
    raw["requiredOutputs"] = serde_json::json!([
        {"path":"src/result.txt","change":"newOrChanged","content":"nonempty"},
        {"path":"src/present.txt","change":"newOrChanged","content":"present"}
    ]);
    serde_json::from_value(raw)
}

async fn refuse_unprepared_output_checkout(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    let mut unprepared = required_output_execute_input(card, revision)?;
    unprepared.workspace_strategy = Some(WorkspaceStrategy::Worktree {
        base_ref: "HEAD".into(),
        branch: None,
        start_from_origin: None,
        repositories: None,
    });
    let refused = board
        .start_stage(&unprepared)
        .await
        .expect_err("strict outputs need pre-launch source capture");
    assert_eq!(
        refused.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(refused.message.contains("prepared checkout"));
    Ok(())
}

fn assert_required_output_evidence(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
    card_id: &str,
    stage_id: &str,
) -> TestResult {
    let proof = board.get_artifact(&WorkflowBoardGetArtifactInput {
        card_id: legion_contracts::ids::WorkflowCardId::new(card_id)?,
        key: Some(format!("baselines/{stage_id}.outputs.json")),
        kind: None,
    })?;
    assert!(proof.content.contains("fileBytesOnly"));
    let dir = root.join(".legion/workflows").join(card_id);
    let capture: serde_json::Value = serde_json::from_slice(&fs::read(
        dir.join("baselines").join(format!("{stage_id}.json")),
    )?)?;
    let result: serde_json::Value = serde_json::from_slice(&fs::read(
        dir.join("baselines")
            .join(format!("{stage_id}.outputs.json")),
    )?)?;
    let packet: serde_json::Value = serde_json::from_slice(&fs::read(
        dir.join("packets").join(stage_id).join("packet.json"),
    )?)?;
    assert_eq!(
        capture["requiredOutputs"]["files"]["src/present.txt"],
        serde_json::Value::Null
    );
    assert_eq!(
        result["declarationDigest"],
        capture["requiredOutputs"]["declarationDigest"]
    );
    assert_eq!(result["scope"], "fileBytesOnly");
    assert_eq!(result["observed"]["src/present.txt"]["bytes"], 0);
    assert_eq!(
        packet["task"]["requiredOutputs"]
            .as_array()
            .ok_or("packet declarations")?
            .len(),
        2
    );
    Ok(())
}

fn required_output_execute_input(
    card_id: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> Result<WorkflowBoardStartStageInput, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "cardId": card_id, "expectedRevision": revision, "stage": "execute", "taskId": "TSK-1"
    }))
}

async fn claim_completion_without_output(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    repo: &Path,
    output: &str,
) -> Result<legion_contracts::workflow_board::WorkflowCardDetail, Box<dyn std::error::Error>> {
    let mut task = m3_task("TSK-1", vec![output], vec![], &[]);
    task.expected_artifacts = Some(vec![output.to_owned()]);
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        board,
        Some(WorkspaceStrategy::Worktree {
            base_ref: "HEAD".to_owned(),
            branch: None,
            start_from_origin: None,
            repositories: None,
        }),
        vec![task],
        Vec::new(),
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Manual,
            procedure: Some("Inspect the generated result".to_owned()),
            check_ids: None,
            command: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    let first = board
        .start_stage(&required_output_execute_input(&cid, revision)?)
        .await?;
    fs::create_dir_all(repo.join("src"))?;
    fs::write(repo.join(output), "wrong checkout\n")?;
    let claimed = board
        .complete_task_from_stage(
            cid.as_str(),
            first.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        claimed.task_executions[0].status,
        WorkflowBoardTaskStatus::Blocked
    );
    assert!(
        claimed.task_executions[0]
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains(output))
    );

    Ok(claimed)
}
