#![forbid(unsafe_code)]
//! M3 Execute stage tests: worktree backfill & reuse, single-mutating task DAG enforcement,
//! post-turn `filesAllowed`/`filesForbidden` diff validation preserving unexpected edits,
//! and `proposeAmendment` / `retryStep` unblocking.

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

#[tokio::test]
async fn removed_worktree_keeps_history_inspectable_and_blocks_activation() -> TestResult {
    Box::pin(missing_workspace::prove()).await
}

#[tokio::test]
async fn expand_contract_retirement_requires_current_transition_evidence() -> TestResult {
    Box::pin(retirement::prove_retirement_gate()).await
}

#[tokio::test]
async fn risk_probe_exit_refuses_dependent_dispatch_without_current_native_evidence() -> TestResult
{
    let (_temp, orch, board, root) = setup_m2_board()?;
    let mut tasks = vec![
        m3_task("probe", vec!["src/probe.txt"], vec![], &[]),
        m3_task("dependent", vec!["src/dependent.txt"], vec![], &["probe"]),
    ];
    let command = vec!["git".into(), "diff".into(), "--exit-code".into()];
    tasks[0].verification_commands = Some(vec![command.clone()]);
    tasks[1].verification_commands = None;
    let (card, revision) = Box::pin(setup_approved_m3_card(&board, None, tasks, vec![WorkflowBoardPlannedCheck { owner_task_id: None, description:None, criterion_id:None, id:"probe-check".into(), argv:command }], vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Observe actual behavior"}))?])).await?;
    let updated = board.update_plan(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":revision,"strategy":"risk-first","strategyMetadata":{"uncertainty":"Can the existing entry point run?","probeTaskId":"probe","dependentTaskIds":["dependent"],"probeExitCriterion":{"checkId":"probe-check","expectedExitCode":0}}}))?).await?;
    let approved = board
        .approve_plan(
            &serde_json::from_value(
                serde_json::json!({"cardId":card,"expectedRevision":updated.revision}),
            )?,
            "client",
        )
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_tasks SET status='completed' WHERE card_id=?1 AND task_id='probe'",[card.as_str()])?;
    }
    let error = board.start_stage(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":approved.revision,"stage":"execute","taskId":"dependent"}))?).await.expect_err("A completed probe cannot replace its declared exit check");
    assert!(error.message.contains("probe-check"), "{error}");
    let before_attempt = board
        .run_planned_check(card.as_str(), "probe-check", None)
        .await?;
    let old = board.start_stage(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":before_attempt.summary.revision,"stage":"execute","taskId":"dependent"}))?).await.expect_err("A passing check before any probe attempt cannot discharge the probe exit");
    assert!(old.message.contains("probe-check"), "{old}");
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "UPDATE workflow_board_tasks SET status='todo' WHERE card_id=?1 AND task_id='probe'",
            [card.as_str()],
        )?;
    }
    let probe = board.start_stage(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":before_attempt.summary.revision,"stage":"execute","taskId":"probe"}))?).await?;
    let readme = Path::new(&root).join("README.md");
    let original = fs::read(&readme)?;
    fs::write(&readme, "A failing controlled probe change")?;
    let failed = board
        .run_planned_check(card.as_str(), "probe-check", None)
        .await?;
    assert_eq!(
        failed.check_receipts[0].status,
        legion_contracts::workflow_board::WorkflowBoardCheckStatus::Failed
    );
    fs::write(&readme, original)?;
    let checked = board
        .run_planned_check(card.as_str(), "probe-check", None)
        .await?;
    assert_eq!(
        Some(checked.check_receipts[0].status),
        Some(legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed)
    );
    board
        .complete_task_from_stage(
            card.as_str(),
            probe.stage_run_id.as_str(),
            "probe",
            "completed",
            None,
        )
        .await?;
    fs::write(
        Path::new(&root).join("probe-drift.txt"),
        "Changed after the probe receipt",
    )?;
    let current =
        board.get_card_detail(&serde_json::from_value(serde_json::json!({"cardId":card}))?)?;
    let drift = board.start_stage(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":current.summary.revision,"stage":"execute","taskId":"dependent"}))?).await;
    assert!(
        drift.is_err(),
        "A changed source must not reuse the prior probe exit receipt"
    );
    let fresh = board
        .run_planned_check(card.as_str(), "probe-check", None)
        .await?;
    let stage = board.start_stage(&serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":fresh.summary.revision,"stage":"execute","taskId":"dependent"}))?).await?;
    assert_eq!(stage.task_id.as_deref(), Some("dependent"));
    Ok(())
}

#[tokio::test]
async fn ordered_native_checks_require_red_before_green_for_this_attempt() -> TestResult {
    for terminal in [false, true] {
        testing_order::prove_ordered_checks(terminal).await?;
    }
    Ok(())
}

#[tokio::test]
async fn ordered_native_checks_exclude_resolution_and_spawn_failures() -> TestResult {
    testing_order::prove_failed_launches().await
}

#[tokio::test]
async fn required_output_predicates_bind_changed_bytes_for_both_settlement_paths() -> TestResult {
    for terminal in [false, true] {
        Box::pin(prove_required_output_predicates(terminal)).await?;
    }
    Ok(())
}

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

#[tokio::test]
async fn execute_requires_current_runner_receipts_for_declared_task_checks() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let argv = ["git", "status", "--short"].map(str::to_owned).to_vec();
    let mut task = m3_task("TSK-1", vec!["proof.txt"], vec![], &[]);
    task.verification_commands = Some(vec![argv.clone()]);
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![task],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "CHK-REQUIRED".to_owned(),
            criterion_id: Some("AC-01".to_owned()),
            argv,
            description: Some("Check repository status".to_owned()),
        }],
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["CHK-REQUIRED".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    let path = Path::new(&repo_str).join("proof.txt");
    fs::write(&path, "Initial proof\n")?;
    let mut revision = revision;
    for scenario in ["missing", "stale", "current"] {
        let stage = board
            .start_stage(&required_output_execute_input(&cid, revision)?)
            .await?;
        if scenario != "missing" {
            let checked = board
                .run_planned_check(cid.as_str(), "CHK-REQUIRED", Some(stage.revision))
                .await?;
            assert!(
                checked
                    .check_receipts
                    .iter()
                    .any(|receipt| receipt.check_id == "CHK-REQUIRED"
                        && receipt.exit_code == Some(0))
            );
        }
        if scenario == "stale" {
            fs::write(&path, "Proof changed after the check\n")?;
        }
        let result = board
            .complete_task_from_stage(
                cid.as_str(),
                stage.stage_run_id.as_str(),
                "TSK-1",
                "completed",
                None,
            )
            .await?;
        let task = &result.task_executions[0];
        if scenario == "current" {
            assert_eq!(task.status, WorkflowBoardTaskStatus::Completed);
        } else {
            assert_eq!(
                task.status,
                WorkflowBoardTaskStatus::Blocked,
                "{scenario} evidence cannot complete the task"
            );
            assert!(
                task.last_error
                    .as_deref()
                    .is_some_and(|error| error.contains("CHK-REQUIRED"))
            );
            revision = board
                .retry_step(&WorkflowBoardRetryStepInput {
                    change_disposition: None,
                    card_id: cid.clone(),
                    expected_revision: result.summary.revision,
                    step_kind: WorkflowBoardRetryStepKind::Task,
                    target_id: Some("TSK-1".to_owned()),
                    reason: None,
                })
                .await?
                .revision;
        }
    }
    Ok(())
}

#[tokio::test]
async fn execute_checks_required_outputs_for_agent_and_terminal_settlement() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let output = "src/result.txt";
    let claimed = Box::pin(claim_completion_without_output(
        &board,
        Path::new(&repo_str),
        output,
    ))
    .await?;
    let cid = claimed.summary.card_id;
    let launch = |revision| required_output_execute_input(&cid, revision);
    let get_card = WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    };

    let retry = |expected_revision| WorkflowBoardRetryStepInput {
        change_disposition: None,
        card_id: cid.clone(),
        expected_revision,
        step_kind: WorkflowBoardRetryStepKind::Task,
        target_id: Some("TSK-1".to_owned()),
        reason: None,
    };
    let retry_revision = board
        .retry_step(&retry(claimed.summary.revision))
        .await?
        .revision;
    let second = board.start_stage(&launch(retry_revision)?).await?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "task-output-test".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    let observed = board.get_card_detail(&get_card)?;
    assert_eq!(
        observed.task_executions[0].status,
        WorkflowBoardTaskStatus::Blocked
    );
    let stage = observed
        .stage_runs
        .iter()
        .find(|stage| stage.id == second.stage_run_id)
        .ok_or("second attempt missing")?;
    assert_eq!(stage.status, WorkflowBoardStageRunStatus::Failed);
    let worktree = stage
        .worktree_path
        .as_deref()
        .ok_or("task worktree missing")?;

    let retry_revision = board
        .retry_step(&retry(observed.summary.revision))
        .await?
        .revision;
    let third = board.start_stage(&launch(retry_revision)?).await?;
    fs::create_dir_all(Path::new(worktree).join("src"))?;
    fs::write(Path::new(worktree).join(output), "expected result\n")?;
    let late = board
        .complete_task_from_stage(
            cid.as_str(),
            second.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await
        .expect_err("the old attempt cannot settle the retry");
    assert_eq!(
        late.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    let completed = board.get_card_detail(&get_card)?;
    assert_eq!(
        completed.task_executions[0].status,
        WorkflowBoardTaskStatus::Completed
    );
    assert!(
        completed
            .stage_runs
            .iter()
            .any(|stage| stage.id == third.stage_run_id
                && stage.status == WorkflowBoardStageRunStatus::Completed)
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

#[tokio::test]
async fn execute_recovers_accepted_workflow_before_board_claim_without_relaunch() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-RECOVER", vec!["src/recover.txt"], vec![], &[])],
        Vec::new(),
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Manual,
            procedure: Some("Inspect the recovered task".to_owned()),
            check_ids: None,
            command: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    let request = |revision| -> Result<WorkflowBoardStartStageInput, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "cardId": cid, "expectedRevision": revision, "stage": "execute", "taskId": "TSK-RECOVER"
        }))
    };
    let started = board.start_stage(&request(revision)?).await?;
    let packet = Path::new(&repo_str)
        .join(".legion/workflows")
        .join(cid.as_str())
        .join("packets")
        .join(started.stage_run_id.as_str())
        .join("packet.json");
    let original_packet = fs::read(&packet)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        conn.execute(
            "UPDATE workflow_board_stage_runs SET status = 'pending', thread_id = NULL, workflow_run_id = NULL
             WHERE id = ?1", [started.stage_run_id.as_str()],
        )?;
        conn.execute(
            "UPDATE workflow_board_tasks SET status = 'todo', active_stage_run_id = NULL, attempt_count = 0
             WHERE card_id = ?1", [cid.as_str()],
        )?;
        conn.execute(
            "UPDATE workflow_steps SET thread_id = NULL WHERE run_id = ?1",
            [started.run_id.as_ref().ok_or("missing run")?.as_str()],
        )?;
    }
    let uncertain = board
        .start_stage(&request(started.revision)?)
        .await
        .expect_err("an accepted workflow without a known thread must not be launched again");
    assert_eq!(
        uncertain.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(uncertain.message.contains("unconfirmed workflow outcome"));
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        conn.execute(
            "UPDATE workflow_steps SET thread_id = ?2 WHERE run_id = ?1 AND status = 'running'",
            rusqlite::params![
                started.run_id.as_ref().ok_or("missing run")?.as_str(),
                started.thread_id.as_str()
            ],
        )?;
    }
    let recovered = board.start_stage(&request(started.revision)?).await?;
    assert_eq!(recovered.stage_run_id, started.stage_run_id);
    assert_eq!(recovered.run_id, started.run_id);
    assert_eq!(recovered.thread_id, started.thread_id);
    assert!(recovered.resumed);
    assert_eq!(fs::read(&packet)?, original_packet);
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        conn.execute(
            "UPDATE workflow_board_stage_runs SET status = 'pending', thread_id = NULL, workflow_run_id = NULL
             WHERE id = ?1", [started.stage_run_id.as_str()],
        )?;
    }
    let relinked = board.start_stage(&request(recovered.revision)?).await?;
    assert_eq!(
        relinked.revision, recovered.revision,
        "a committed claim must not be applied twice"
    );
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    let counts: (i64, i64) = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM workflow_runs WHERE workflow = 'workflowBoard.execute'),
                (SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id = ?1 AND stage = 'execute')",
        [cid.as_str()], |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(counts, (1, 1));
    Ok(())
}

#[tokio::test]
async fn execute_worktree_backfill_dag_single_mutating_task_and_contract_violation_preservation()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let _repo_dir = Path::new(&repo_str);
    let tasks = vec![
        m3_task("TSK-1", vec!["src/a.txt"], vec!["secrets/**"], &[]),
        m3_task("TSK-2", vec!["src/b.txt"], vec!["secrets/**"], &["TSK-1"]),
        m3_task("TSK-3", vec!["src/c.txt"], vec![], &[]),
    ];
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Verify tasks".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Worktree {
            base_ref: "HEAD".to_owned(),
            branch: None,
            start_from_origin: None,
            repositories: None,
        }),
        tasks,
        Vec::new(),
        acs,
    ))
    .await?;

    // Start TSK-1 (with WorkspaceStrategy::Worktree -> backfills worktree_path on card).
    let started_t1 = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: rev,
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
    assert_eq!(started_t1.task_id.as_deref(), Some("TSK-1"));
    assert!(!started_t1.resumed);

    let detail_after_t1 = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let card_wt = detail_after_t1
        .stage_runs
        .iter()
        .find(|sr| sr.id == started_t1.stage_run_id)
        .and_then(|sr| sr.worktree_path.clone())
        .ok_or("missing worktree_path on execute stage run")?;
    let wt_dir = Path::new(&card_wt);
    assert!(wt_dir.is_dir());
    let packet_path = wt_dir
        .join(".legion/workflows")
        .join(cid.as_str())
        .join("packets")
        .join(started_t1.stage_run_id.as_str())
        .join("packet.json");
    let packet_bytes = fs::read(&packet_path)?;
    let packet: serde_json::Value = serde_json::from_slice(&packet_bytes)?;
    assert_eq!(packet["stageRunId"], started_t1.stage_run_id.as_str());
    assert_eq!(packet["effectiveAssurance"]["assessment"], "resolvedLaunch");
    assert!(
        packet["effectiveAssurance"]["limitations"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert_eq!(packet["task"]["taskId"], "TSK-1");
    assert_eq!(
        packet["task"]["filesAllowed"],
        serde_json::json!(["src/a.txt"])
    );
    assert_eq!(
        packet["planApproval"]["id"],
        detail_after_t1
            .plan_approval
            .as_ref()
            .ok_or("missing plan approval")?
            .id
            .as_str()
    );
    assert_eq!(packet["source"]["assurance"], "mutable-workspace-snapshot");
    assert!(
        packet["source"]["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:"))
    );
    let resumed = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: started_t1.revision,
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
    assert!(resumed.resumed);
    assert_eq!(resumed.stage_run_id, started_t1.stage_run_id);
    assert_eq!(fs::read(&packet_path)?, packet_bytes);
    fs::write(&packet_path, b"{}")?;
    let rejected = board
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
        .await
        .expect_err("tampered dispatch context must block resume");
    assert_eq!(
        rejected.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );
    fs::write(&packet_path, &packet_bytes)?;

    // Starting dependent TSK-2 or concurrent TSK-3 while TSK-1 is in_progress must fail.
    for other_task in ["TSK-2", "TSK-3"] {
        let err = board
            .start_stage(&WorkflowBoardStartStageInput {
                card_id: cid.clone(),
                expected_revision: started_t1.revision,
                stage: WorkflowBoardStageRunStage::Execute,
                task_id: Some(other_task.to_owned()),
                stable_launch_key: None,
                model_selection: None,
                runtime_mode: None,
                interaction_mode: None,
                workspace_strategy: None,
                acknowledge_unsupported_policies: None,
                acknowledged_policies: None,
            })
            .await
            .expect_err("concurrent or blocked task must be rejected");
        assert_eq!(err.code, WorkflowBoardRequestErrorCode::ContractConflict);
    }

    // Complete TSK-1 cleanly (only allowed file touched).
    fs::create_dir_all(wt_dir.join("src"))?;
    fs::write(wt_dir.join("src/a.txt"), "clean edit\n")?;
    let t1_done = board
        .complete_task_from_stage(
            cid.as_str(),
            started_t1.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        t1_done
            .task_executions
            .iter()
            .find(|t| t.task_id == "TSK-1")
            .map(|t| t.status),
        Some(WorkflowBoardTaskStatus::Completed)
    );
    assert_eq!(
        t1_done
            .file_contract_reports
            .iter()
            .find(|r| r.task_id == "TSK-1")
            .map(|r| r.status),
        Some(WorkflowBoardFileContractStatus::Clean)
    );

    // Start TSK-2 and verify it reuses the EXACT same card worktree.
    let started_t2 = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: t1_done.summary.revision,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: Some("TSK-2".to_owned()),
            stable_launch_key: Some("original-task-two".to_owned()),
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    let detail_t2 = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let t2_wt = detail_t2
        .stage_runs
        .iter()
        .find(|sr| sr.id == started_t2.stage_run_id)
        .and_then(|sr| sr.worktree_path.clone())
        .ok_or("missing worktree_path on TSK-2")?;
    assert_eq!(t2_wt, card_wt);

    // Modify both allowed `src/b.txt` and unexpected `src/unexpected.txt` -> blocked & preserved.
    fs::write(wt_dir.join("src/b.txt"), "b edit\n")?;
    fs::write(wt_dir.join("src/unexpected.txt"), "preserve-me\n")?;
    let viol_detail = board
        .complete_task_from_stage(
            cid.as_str(),
            started_t2.stage_run_id.as_str(),
            "TSK-2",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        viol_detail.summary.next_action.as_deref(),
        Some("resolve_contract_violation")
    );
    let report = viol_detail
        .file_contract_reports
        .iter()
        .find(|r| r.task_id == "TSK-2")
        .ok_or("missing TSK-2 violation report")?;
    assert_eq!(
        report.status,
        WorkflowBoardFileContractStatus::ViolationPending
    );
    assert!(report.preserved_in_worktree);
    assert!(
        report
            .unexpected_files
            .iter()
            .any(|f| f == "src/unexpected.txt")
    );
    assert_eq!(
        fs::read_to_string(wt_dir.join("src/unexpected.txt"))?,
        "preserve-me\n"
    );

    // Propose a plan amendment expanding TSK-2's allowed files -> routes to Plan with stale plan approval.
    let amended = board
        .propose_amendment(
            &WorkflowBoardProposeAmendmentInput {
                change_disposition: None,
                card_id: cid.clone(),
                expected_revision: viol_detail.summary.revision,
                target_stage: Some(WorkflowBoardAmendmentTargetStage::Plan),
                reason: "Include src/unexpected.txt in TSK-2".to_owned(),
                summary: Some("Expand TSK-2 scope".to_owned()),
                source_task_id: Some("TSK-2".to_owned()),
                unexpected_files: Some(vec!["src/unexpected.txt".to_owned()]),
                tasks: Some(vec![
                    m3_task("TSK-1", vec!["src/a.txt"], vec!["secrets/**"], &[]),
                    m3_task(
                        "TSK-2",
                        vec!["src/b.txt", "src/unexpected.txt"],
                        vec!["secrets/**"],
                        &["TSK-1"],
                    ),
                ]),
                planned_checks: None,
                ac_mappings: None,
                deliverables: None,
            },
            "client",
        )
        .await?;
    assert_eq!(amended.stage, WorkflowBoardStage::Plan);
    assert_eq!(
        amended.plan_approval.as_ref().map(|a| a.status),
        Some(legion_contracts::workflow_board::WorkflowBoardApprovalStatus::Stale)
    );

    // Approve amended plan and start TSK-2: TSK-1 must remain Completed, TSK-2 starts InProgress.
    let reapproved = board
        .approve_plan(
            &WorkflowBoardApprovePlanInput {
                card_id: cid.clone(),
                expected_revision: amended.revision,
                expected_spec_digest: None,
                expected_plan_digest: None,
            },
            "client",
        )
        .await?;
    assert_eq!(
        reapproved
            .card
            .tasks
            .iter()
            .find(|t| t.task_id == "TSK-1")
            .and_then(|t| t.status),
        Some(WorkflowBoardTaskStatus::Completed)
    );
    let stale_key = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: reapproved.revision,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: Some("TSK-2".to_owned()),
            stable_launch_key: Some("original-task-two".to_owned()),
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await
        .expect_err("a superseded task attempt key cannot dispatch a newly approved plan");
    assert_eq!(
        stale_key.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    let resumed_t2 = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: reapproved.revision,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: Some("TSK-2".to_owned()),
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    assert_eq!(resumed_t2.task_id.as_deref(), Some("TSK-2"));
    let after_t2_start = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(
        after_t2_start
            .task_executions
            .iter()
            .find(|t| t.task_id == "TSK-1")
            .map(|t| t.status),
        Some(WorkflowBoardTaskStatus::Completed)
    );
    assert_eq!(
        after_t2_start
            .task_executions
            .iter()
            .find(|t| t.task_id == "TSK-2")
            .map(|t| t.status),
        Some(WorkflowBoardTaskStatus::InProgress)
    );
    Ok(())
}

#[tokio::test]
async fn dirty_main_checkout_does_not_cause_false_contract_conflict_on_new_worktree() -> TestResult
{
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    // Dirty and untracked files in main project checkout before card launches Worktree.
    fs::write(repo_dir.join("README.md"), "# Dirty main checkout\n")?;
    fs::write(repo_dir.join("untracked_main.tmp"), "ignore me\n")?;

    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Verify clean worktree".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Worktree {
            base_ref: "HEAD".to_owned(),
            branch: None,
            start_from_origin: None,
            repositories: None,
        }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        Vec::new(),
        acs,
    ))
    .await?;

    let started = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: rev,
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
    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let wt_path = detail
        .stage_runs
        .iter()
        .find(|sr| sr.id == started.stage_run_id)
        .and_then(|sr| sr.worktree_path.clone())
        .ok_or("missing worktree_path")?;
    let brief = board.get_artifact(&WorkflowBoardGetArtifactInput {
        card_id: cid.clone(),
        key: Some("execute-brief.md".to_owned()),
        kind: None,
    })?;
    assert!(
        brief.content.contains(&wt_path),
        "execute-brief.md must record materialized worktree path `{wt_path}`"
    );

    let wt_dir = Path::new(&wt_path);
    fs::create_dir_all(wt_dir.join("src"))?;
    fs::write(wt_dir.join("src/a.txt"), "clean worktree edit\n")?;
    let completed = board
        .complete_task_from_stage(
            cid.as_str(),
            started.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        completed
            .file_contract_reports
            .iter()
            .find(|r| r.task_id == "TSK-1")
            .map(|r| r.status),
        Some(WorkflowBoardFileContractStatus::Clean)
    );
    Ok(())
}
