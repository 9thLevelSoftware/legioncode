use super::{
    TestResult, m3_task, required_output_execute_input, setup_approved_m3_card, setup_m2_board,
};
use legion_contracts::workflow_board::{
    WorkflowBoardGetArtifactInput, WorkflowBoardGetCardInput, WorkflowBoardPlannedCheck,
    WorkflowBoardRetryStepInput, WorkflowBoardRetryStepKind, WorkflowBoardTaskStatus,
};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_server_runtime::RuntimeOutboxExecutor;
use std::{fs, path::Path};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OrderProof {
    scope: String,
    stage_run_id: String,
    red: PhaseProof,
    green: PhaseProof,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhaseProof {
    receipt_id: String,
    sequence: i64,
    source_digest: String,
    runner_digest: String,
    red_receipt_id: Option<String>,
    files: std::collections::BTreeMap<String, Option<FileProof>>,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
struct FileProof {
    digest: String,
    bytes: u64,
}

const CHECK: &str = "import fs from 'node:fs'; process.exit(fs.readFileSync('src/ordered.txt','utf8') === 'fixed' ? 0 : 1);\n";

fn task(
    argv: Vec<String>,
) -> Result<legion_contracts::workflow_board::WorkflowBoardTaskContract, serde_json::Error> {
    let mut task = m3_task(
        "TSK-1",
        vec!["src/ordered.txt", "tests/ordered.mjs"],
        vec![],
        &[],
    );
    task.verification_commands = Some(vec![argv]);
    task.testing_intent = Some(serde_json::from_value(
        serde_json::json!({"orderEvidence":{"checkId":"CHK-ORDER","testPaths":["tests/ordered.mjs"],"implementationPaths":["src/ordered.txt"]}}),
    )?);
    Ok(task)
}

pub(super) async fn prove_ordered_checks(terminal: bool) -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    fs::create_dir_all(root.join("tests"))?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/ordered.txt"), "broken")?;
    let argv = vec!["node".to_owned(), "tests/ordered.mjs".to_owned()];
    let (card,mut revision)=Box::pin(setup_approved_m3_card(&board,None,vec![task(argv.clone())?],vec![WorkflowBoardPlannedCheck{owner_task_id:None,id:"CHK-ORDER".into(),criterion_id:Some("AC-01".into()),argv,description:Some("Observed ordered check".into())}],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect behavior"}))?])).await?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "ordered-check-proof".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    for scenario in [
        "green-only",
        "red-only",
        "prior-attempt-red",
        "changed-test",
        "ordered",
    ] {
        fs::write(root.join("src/ordered.txt"), "broken")?;
        let stage = board
            .start_stage(&required_output_execute_input(&card, revision)?)
            .await?;
        fs::write(root.join("tests/ordered.mjs"), CHECK)?;
        if ["red-only", "changed-test", "ordered"].contains(&scenario) {
            board
                .run_planned_check(card.as_str(), "CHK-ORDER", None)
                .await?;
        }
        if scenario != "red-only" {
            if scenario == "changed-test" {
                fs::write(
                    root.join("tests/ordered.mjs"),
                    format!("{CHECK}// changed test bytes\n"),
                )?;
            }
            fs::write(root.join("src/ordered.txt"), "fixed")?;
            board
                .run_planned_check(card.as_str(), "CHK-ORDER", None)
                .await?;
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
        if scenario == "ordered" {
            assert_eq!(
                task.status,
                WorkflowBoardTaskStatus::Completed,
                "terminal={terminal}"
            );
            assert_order_proof(&board, &card, &stage.stage_run_id)?;
        } else {
            assert_eq!(
                task.status,
                WorkflowBoardTaskStatus::Blocked,
                "{scenario} terminal={terminal}"
            );
            assert!(
                task.last_error
                    .as_deref()
                    .is_some_and(|message| message.contains("Ordered native check evidence")),
                "{:?}",
                task.last_error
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

fn assert_order_proof(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    stage: &legion_contracts::ids::WorkflowBoardStageRunId,
) -> TestResult {
    let artifact = board.get_artifact(&WorkflowBoardGetArtifactInput {
        card_id: card.clone(),
        key: Some(format!("baselines/{stage}.testing-order.json")),
        kind: None,
    })?;
    let proof: OrderProof = serde_json::from_str(&artifact.content)?;
    assert_eq!(proof.scope, "orderedNativeCheckEvidence");
    assert_eq!(proof.stage_run_id, stage.as_str());
    assert_ne!(proof.red.source_digest, proof.green.source_digest);
    assert_eq!(proof.red.runner_digest, proof.green.runner_digest);
    assert_eq!(proof.green.red_receipt_id, Some(proof.red.receipt_id));
    assert_eq!(
        proof.red.files.get("tests/ordered.mjs"),
        proof.green.files.get("tests/ordered.mjs")
    );
    assert!(proof.red.sequence < proof.green.sequence);
    Ok(())
}

pub(super) async fn prove_failed_launches() -> TestResult {
    for resolved in [false, true] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        fs::create_dir_all(root.join("tests"))?;
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/ordered.txt"), "broken")?;
        fs::write(root.join("tests/ordered.mjs"), CHECK)?;
        let program = root.join(if resolved {
            "invalid-order-runner.exe"
        } else {
            "missing-order-runner.exe"
        });
        if resolved {
            // A missing interpreter fails to spawn everywhere; macOS runs plain text with `sh`.
            fs::write(&program, "#!/legioncode-missing-interpreter\n")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
            }
        }
        let argv = vec![program.to_string_lossy().into_owned()];
        let (card,revision)=Box::pin(setup_approved_m3_card(&board,None,vec![task(argv.clone())?],vec![WorkflowBoardPlannedCheck{owner_task_id:None,id:"CHK-ORDER".into(),criterion_id:Some("AC-01".into()),argv,description:None}],vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect behavior"}))?])).await?;
        let stage = board
            .start_stage(&required_output_execute_input(&card, revision)?)
            .await?;
        let error = board
            .run_planned_check(card.as_str(), "CHK-ORDER", None)
            .await
            .expect_err("resolution or spawn failure");
        // An OS spawn error cannot prove no process started, so the checkout is quarantined.
        let expected = if resolved {
            legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition
        } else {
            legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::LaunchFailed
        };
        assert_eq!(
            error.code, expected,
            "resolved={resolved}: {}",
            error.message
        );
        {
            let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
            let reds:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_testing_order_checks WHERE stage_run_id=?1 AND phase='red'",[stage.stage_run_id.as_str()],|row|row.get(0))?;
            assert_eq!(reds, 0);
            let receipt = conn.query_row("SELECT c.runner_digest FROM workflow_board_check_receipts r JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id WHERE r.card_id=?1",[card.as_str()],|row|row.get::<_, Option<String>>(0));
            if resolved {
                assert!(matches!(receipt, Err(rusqlite::Error::QueryReturnedNoRows)));
                let unsettled: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_planned_check_claims WHERE card_id=?1 AND phase='claimed'",[card.as_str()],|row|row.get(0))?;
                assert_eq!(unsettled, 1);
            } else {
                assert_eq!(receipt?, None);
            }
        }
        let detail = board
            .complete_task_from_stage(
                card.as_str(),
                stage.stage_run_id.as_str(),
                "TSK-1",
                "completed",
                None,
            )
            .await?;
        assert_eq!(
            detail.task_executions[0].status,
            WorkflowBoardTaskStatus::Blocked
        );
    }
    Ok(())
}
