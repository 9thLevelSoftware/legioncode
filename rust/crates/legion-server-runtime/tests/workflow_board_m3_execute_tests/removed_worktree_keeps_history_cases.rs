use super::*;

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
    fs::create_dir_all(Path::new(&root).join("src"))?;
    fs::write(Path::new(&root).join("src/probe.txt"), "Probe result")?;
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
        Box::pin(testing_order::prove_ordered_checks(terminal)).await?;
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
        if scenario == "missing" {
            fs::write(&path, "Implemented proof\n")?;
        }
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
                    complete_without_changes: None,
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
        complete_without_changes: None,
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
