#![forbid(unsafe_code)]
//! M3 planned `argv` check runner, credential scrubbing, snapshot digest binding & auto-staleness,
//! `.legion/workflows/` exclusion, `getCardDiff`, and interrupted-action recovery tests.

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

#[tokio::test]
async fn immutable_candidate_check_binds_copied_input_and_refuses_mutable_fallback() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let root = Path::new(&repo);
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let _host_probe = std::net::TcpStream::connect(listener.local_addr()?)?;
    let source = format!("import errno, pathlib, socket\nprobe=socket.socket()\nprobe.settimeout(2)\nassert probe.connect_ex(('127.0.0.1', {port})) != 0, 'host network reachable'\nprobe.close()\np=pathlib.Path('/candidate/probe.py')\ntry:\n p.write_text('changed')\nexcept OSError as e:\n assert e.errno==errno.EROFS\nelse:\n raise AssertionError('writable candidate')\nassert not pathlib.Path('/mnt/d').exists()\nassert not pathlib.Path('/home/dasbl').exists()\nprint('COPIED_CHECK_OK')\n").into_bytes();
    fs::write(root.join("probe.py"), &source)?;
    let digest = legion_workflows::sha256_prefixed(&source);
    let argv = vec![
        "/usr/bin/python3".into(),
        "-I".into(),
        "/candidate/probe.py".into(),
    ];
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("task", vec!["probe.py"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "immutable".into(),
            argv,
            criterion_id: None,
            description: None,
        }],
        vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Observe copied candidate behavior"}))?],
    ))
    .await?;
    let updated = board.update_plan(&serde_json::from_value(serde_json::json!({"cardId":cid,"expectedRevision":revision,"requiredPreventiveControls":[{"control":"networkDenied","stage":"check","checkId":"immutable"}],"immutableCheckCandidates":[{"checkId":"immutable","path":"probe.py","digest":digest}]}))?).await?;
    let approved = board
        .approve_plan(
            &serde_json::from_value(
                serde_json::json!({"cardId":cid,"expectedRevision":updated.revision}),
            )?,
            "client",
        )
        .await?;
    let result = board
        .run_planned_check(cid.as_str(), "immutable", Some(approved.revision))
        .await;
    if !cfg!(target_os = "linux")
        || (result.is_err() && std::env::var_os("LEGION_TEST_REQUIRE_IMMUTABLE_CHECK").is_none())
    {
        assert!(
            result.is_err(),
            "unsupported host must not run a mutable fallback"
        );
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [cid.as_str()],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
        let error = result.expect_err("unavailable route must fail closed");
        assert!(error.message.contains("unavailable") || error.message.contains("unverified"));
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        let checked = result?;
        let receipt = assert_copied_receipt(&checked, &digest)?;
        let receipt_id = receipt.id.as_deref().ok_or("missing receipt")?;
        {
            let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
            let saved:String=conn.query_row("SELECT candidate_digest FROM workflow_board_immutable_check_inputs WHERE receipt_id=?1",[receipt_id],|r|r.get(0))?;
            assert_eq!(saved, digest);
            assert!(conn.execute("UPDATE workflow_board_immutable_check_inputs SET candidate_digest='changed' WHERE receipt_id=?1",[receipt_id]).is_err());
        }
        fs::write(root.join("probe.py"), b"raise SystemExit(1)\n")?;
        assert!(
            board
                .run_planned_check(cid.as_str(), "immutable", None)
                .await
                .is_err()
        );
        let after = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: cid.clone(),
            project_id: None,
        })?;
        assert_ne!(
            after.check_receipts[0].status,
            WorkflowBoardCheckStatus::Passed
        );
        fs::write(root.join("probe.py"), &source)?;
        let after_revert = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: cid.clone(),
            project_id: None,
        })?;
        assert_ne!(
            after_revert.check_receipts[0].status,
            WorkflowBoardCheckStatus::Passed,
            "reverted input cannot revive invalidated proof"
        );
    }
    Ok(())
}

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

#[tokio::test]
async fn acceptance_rechecks_source_capture_hidden_by_git_index_flags() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let root = Path::new(&repo_str);
    let (cid, rev) = setup_source_capture_card(&board, "node").await?;
    let checked = board
        .run_planned_check(cid.as_str(), "chk-source", Some(rev))
        .await?;
    let snapshot = checked.check_receipts[0].product_snapshot_digest.clone();
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(["update-index", "--assume-unchanged", "README.md"])
        .status()?;
    assert!(status.success());
    fs::write(
        root.join("README.md"),
        "source changed outside the index diff\n",
    )?;
    let before = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(before.check_receipts[0].product_snapshot_digest, snapshot);
    let request = WorkflowBoardApproveDeliveryInput {
        card_id: cid.clone(),
        expected_revision: checked.summary.revision,
        expected_product_snapshot_digest: snapshot,
        note: None,
    };
    board
        .approve_delivery(&request, "client")
        .await
        .expect_err("stale source cannot be accepted");
    let after = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(
        after.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    assert_source_capture_persisted(
        &orch,
        cid.as_str(),
        checked.check_receipts[0]
            .id
            .as_deref()
            .ok_or("missing native receipt ID")?,
    )?;
    let repeated = board
        .run_planned_check(cid.as_str(), "chk-source", Some(after.summary.revision))
        .await?;
    assert_eq!(
        repeated.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed
    );
    fs::OpenOptions::new()
        .write(true)
        .open(root.join("README.md"))?
        .set_len(768 * 1024 * 1024 + 1)?;
    let unavailable = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                expected_revision: repeated.summary.revision,
                ..request
            },
            "client",
        )
        .await
        .expect_err("unsupported capture must block acceptance");
    assert_eq!(
        unavailable.code,
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete
    );
    let final_detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(
        final_detail.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    Ok(())
}

#[tokio::test]
async fn acceptance_stales_a_check_when_its_external_executable_changes() -> TestResult {
    let (_tmp, _orch, board, _repo) = setup_m2_board()?;
    let program_dir = tempfile::tempdir()?;
    let name = format!("node{}", std::env::consts::EXE_SUFFIX);
    let installed = std::env::split_paths(&std::env::var_os("PATH").ok_or("missing PATH")?)
        .map(|entry| entry.join(&name))
        .find(|path| path.is_file())
        .ok_or("missing Node.js check fixture")?;
    let program = program_dir.path().join(name);
    fs::copy(installed, &program)?;
    let (cid, revision) =
        setup_source_capture_card(&board, program.to_str().ok_or("path")?).await?;
    let checked = board
        .run_planned_check(cid.as_str(), "chk-source", Some(revision))
        .await?;
    assert_eq!(
        checked.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed
    );
    fs::OpenOptions::new()
        .append(true)
        .open(program)?
        .write_all(b"toolchain drift")?;
    let _ = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                card_id: cid.clone(),
                expected_revision: checked.summary.revision,
                expected_product_snapshot_digest: checked.check_receipts[0]
                    .product_snapshot_digest
                    .clone(),
                note: None,
            },
            "client",
        )
        .await;
    let after = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(
        after.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    Ok(())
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

#[tokio::test]
async fn planned_argv_checks_scrub_env_bind_snapshots_and_exclude_board_metadata() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    fs::write(repo_dir.join(".gitignore"), "dependencies/\n")?;
    fs::create_dir(repo_dir.join("dependencies"))?;
    fs::write(
        repo_dir.join("dependencies/installed.txt"),
        "ignored dependency state",
    )?;
    let script_path = repo_dir.join("check_env.mjs");
    fs::write(
        &script_path,
        "const leaked = Object.keys(process.env).filter(k => k.startsWith('OPENAI_') || k.startsWith('ANTHROPIC_') || k.startsWith('LEGION_') || k === 'AWS_SECRET_ACCESS_KEY');\n\
         if (leaked.length) { console.error('LEAKED:' + leaked.join(',')); process.exit(2); }\n\
         console.log('SCRUB_OK');\n",
    )?;

    let checks = vec![WorkflowBoardPlannedCheck {
        owner_task_id: None,
        id: "chk-scrub".to_owned(),
        argv: vec!["node".to_owned(), "check_env.mjs".to_owned()],
        criterion_id: Some("AC-01".to_owned()),
        description: Some("Verify credential scrubbing".to_owned()),
    }];
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Automated,
        check_ids: Some(vec!["chk-scrub".to_owned()]),
        command: None,
        procedure: None,
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        checks,
        acs,
    ))
    .await?;

    // Note: unsafe `set_var` avoided; verify `PATH` / safe base env works and check output is scrubbed + receipt bound.
    let after_check = board
        .run_planned_check(cid.as_str(), "chk-scrub", Some(rev))
        .await?;
    let receipt = after_check
        .check_receipts
        .iter()
        .find(|r| r.check_id == "chk-scrub")
        .ok_or("missing check receipt")?;
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    assert_eq!(receipt.exit_code, Some(0));
    {
        use legion_persistence::workflow_board_repo::planned_check_claims::{EndState, read};

        let conn = orch.sink().db().lock().map_err(|_| "check claim lock")?;
        let receipt_id = receipt
            .id
            .as_deref()
            .ok_or("planned Check receipt ID missing")?;
        let claim = read(&conn, receipt_id)?.ok_or("planned Check claim missing")?;
        assert_eq!(claim.subject.receipt_id, receipt_id);
        assert_eq!(claim.subject.card_id, cid.as_str());
        assert_eq!(claim.subject.check_id, "chk-scrub");
        assert_eq!(
            claim.settlement.map(|settlement| settlement.state),
            Some(EndState::Ended)
        );
    }
    assert!(
        receipt
            .log_ref
            .as_deref()
            .is_some_and(|p| p.starts_with("logs/"))
    );
    let snap1 = receipt
        .product_snapshot_digest
        .clone()
        .ok_or("missing snapshot digest")?;
    assert!(snap1.starts_with("sha256:"));
    let log = fs::read_to_string(
        repo_dir
            .join(".legion/workflows")
            .join(cid.as_str())
            .join(receipt.log_ref.as_ref().ok_or("missing log")?),
    )?;
    assert!(log.contains("source_input_digest: sha256:"));
    let captured: serde_json::Value = serde_json::from_str(
        log.lines()
            .next()
            .ok_or("missing assurance line")?
            .strip_prefix("effective_assurance: ")
            .ok_or("missing assurance header")?,
    )?;
    assert_eq!(captured["route"], "nativeCheck");
    assert_eq!(captured["assessment"], "resolvedLaunch");
    assert!(
        captured["limitations"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(log.contains("assurance: mutable-source endpoint comparison"));
    assert!(log.contains("ignored dependencies"));

    // Writing inside `.legion/workflows/<card-id>/` must NOT stale the check receipt.
    let card_dir = repo_dir.join(".legion/workflows").join(cid.as_str());
    fs::write(card_dir.join("notes.tmp.md"), "board metadata note\n")?;
    let after_meta = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(
        after_meta
            .check_receipts
            .iter()
            .find(|r| r.check_id == "chk-scrub")
            .map(|r| r.status),
        Some(WorkflowBoardCheckStatus::Passed)
    );

    // Modifying a product file in the worktree changes `product_snapshot_digest`, marks receipt `stale`,
    // and appears in `getCardDiff`.
    fs::create_dir_all(repo_dir.join("src"))?;
    fs::write(repo_dir.join("src/product.ts"), "export const x = 1;\n")?;
    let diff = board.get_card_diff(&WorkflowBoardGetCardDiffInput {
        card_id: cid.clone(),
        task_id: None,
        include_patches: Some(true),
    })?;
    assert!(diff.files.iter().any(|f| f.path == "src/product.ts"));
    assert_ne!(
        diff.product_snapshot_digest.as_deref(),
        Some(snap1.as_str())
    );

    let after_prod = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(
        after_prod
            .check_receipts
            .iter()
            .find(|r| r.check_id == "chk-scrub")
            .map(|r| r.status),
        Some(WorkflowBoardCheckStatus::Stale)
    );

    // Interrupted external action blocks Execute until `resumeCard(reconcileInterrupted: true)` reconciles it.
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        record_external_action(
            &conn,
            &RecordExternalActionInput {
                card_id: cid.as_str(),
                id: "ext-int-1",
                action_kind: "git_push",
                target_id: None,
                stage_run_id: None,
                idempotency_key: "idem-chk-1",
                status: "interrupted",
                expected_snapshot_digest: Some(&snap1),
                observed_snapshot_digest: None,
                details_json: "{\"summary\":\"Interrupted action\"}",
            },
            "2026-11-24T12:00:00Z",
        )?;
    }
    let blocked_start = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: after_prod.summary.revision,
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
        .expect_err("interrupted external action must block startStage");
    assert_eq!(
        blocked_start.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );

    let blocked_retry = board
        .retry_step(&WorkflowBoardRetryStepInput {
            change_disposition: None,
            card_id: cid.clone(),
            expected_revision: after_prod.summary.revision,
            step_kind: WorkflowBoardRetryStepKind::Check,
            target_id: Some("chk-scrub".to_owned()),
            reason: Some("Retry while interrupted".to_owned()),
        })
        .await
        .expect_err("interrupted external action must block retryStep");
    assert_eq!(
        blocked_retry.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );

    let blocked_amend = board
        .propose_amendment(
            &WorkflowBoardProposeAmendmentInput {
                change_disposition: None,
                card_id: cid.clone(),
                expected_revision: after_prod.summary.revision,
                target_stage: Some(WorkflowBoardAmendmentTargetStage::Plan),
                reason: "Amend while interrupted".to_owned(),
                summary: None,
                source_task_id: None,
                unexpected_files: None,
                tasks: None,
                planned_checks: None,
                ac_mappings: None,
                deliverables: None,
            },
            "client",
        )
        .await
        .expect_err("interrupted external action must block proposeAmendment");
    assert_eq!(
        blocked_amend.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );

    let paused = board
        .pause_card(&WorkflowBoardPauseCardInput {
            card_id: cid.clone(),
            expected_revision: after_prod.summary.revision,
            reason: Some("Reconcile".to_owned()),
        })
        .await?;
    let blocked_resume = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: cid.clone(),
            expected_revision: paused.revision,
            reconcile_interrupted: Some(false),
            note: None,
        })
        .await
        .expect_err("unreconciled interrupted action must block resumeCard");
    assert_eq!(
        blocked_resume.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );

    let resumed = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: cid.clone(),
            expected_revision: paused.revision,
            reconcile_interrupted: Some(true),
            note: Some("Reconciled external action".to_owned()),
        })
        .await?;
    assert_eq!(resumed.reconciled_count, 1);

    Box::pin(verify_journal_resume_and_missing_retry_errors(
        &orch,
        &board,
        &cid,
        resumed.revision,
    ))
    .await
}

#[tokio::test]
async fn planned_check_rejects_success_when_source_changes_during_run() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let source_dir = repo_dir.join("src");
    fs::create_dir_all(&source_dir)?;
    fs::write(
        source_dir.join("product.ts"),
        "export const value = 'before';\n",
    )?;
    fs::write(
        repo_dir.join("mutate_source.mjs"),
        "import { writeFile } from 'node:fs/promises';\n\
         await writeFile('src/product.ts', \"export const value = 'after';\\n\");\n\
         console.log('source changed');\n",
    )?;

    let checks = vec![WorkflowBoardPlannedCheck {
        owner_task_id: None,
        id: "chk-drift".to_owned(),
        argv: vec!["node".to_owned(), "mutate_source.mjs".to_owned()],
        criterion_id: Some("AC-01".to_owned()),
        description: Some("Must reject source drift during verification".to_owned()),
    }];
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Automated,
        check_ids: Some(vec!["chk-drift".to_owned()]),
        command: None,
        procedure: None,
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        checks,
        acs,
    ))
    .await?;

    let error = board
        .run_planned_check(cid.as_str(), "chk-drift", Some(rev))
        .await
        .expect_err("zero-exit check that changes source must require a rerun");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::ExternalEditDetected
    );

    let card = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    let check = card
        .check_receipts
        .iter()
        .find(|check| check.check_id == "chk-drift")
        .ok_or("missing planned check")?;
    assert_eq!(check.id, None);
    assert_eq!(check.status, WorkflowBoardCheckStatus::Pending);
    Ok(())
}

#[tokio::test]
async fn planned_check_captures_deep_non_git_inputs_and_stales_changed_source() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let checks = vec![WorkflowBoardPlannedCheck {
        owner_task_id: None,
        id: "chk-inputs".to_owned(),
        argv: vec![
            "node".to_owned(),
            "-e".to_owned(),
            "console.log('DEEP_CHECK_STARTED')".to_owned(),
        ],
        criterion_id: Some("AC-01".to_owned()),
        description: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        checks,
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["chk-inputs".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    fs::remove_dir_all(repo_dir.join(".git"))?;
    let deep = repo_dir.join("a/b/c/d/e/f/g/h");
    fs::create_dir_all(&deep)?;
    fs::write(deep.join("required-input.txt"), "Required source input")?;
    let checked = board
        .run_planned_check(cid.as_str(), "chk-inputs", Some(rev))
        .await?;
    let receipt = checked
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "chk-inputs")
        .ok_or("deep source receipt")?;
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    assert_eq!(
        receipt.stdout_excerpt.as_deref(),
        Some("DEEP_CHECK_STARTED")
    );
    fs::write(
        deep.join("required-input.txt"),
        "Changed required source input",
    )?;
    let before = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(
        before.check_receipts[0].product_snapshot_digest,
        receipt.product_snapshot_digest
    );
    board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                card_id: cid.clone(),
                expected_revision: checked.summary.revision,
                expected_product_snapshot_digest: receipt.product_snapshot_digest.clone(),
                note: None,
            },
            "client",
        )
        .await
        .expect_err("changed deep source cannot supply current passing evidence");
    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(detail.check_receipts[0].id, receipt.id);
    assert_eq!(
        detail.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    Ok(())
}

#[tokio::test]
async fn planned_check_captures_empty_gitlink_but_refuses_populated_submodule() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "chk-gitlink".to_owned(),
            argv: vec![
                "node".to_owned(),
                "-e".to_owned(),
                "console.log('verified')".to_owned(),
            ],
            criterion_id: Some("AC-01".to_owned()),
            description: None,
        }],
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["chk-gitlink".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    let gitlink = repo_dir.join(".repos/placeholder");
    fs::create_dir_all(&gitlink)?;
    let output = std::process::Command::new("git")
        .current_dir(repo_dir)
        .args([
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,.repos/placeholder",
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let first = board
        .run_planned_check(cid.as_str(), "chk-gitlink", Some(rev))
        .await?;
    let receipt = first
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "chk-gitlink")
        .ok_or("missing receipt")?;
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    fs::write(gitlink.join("source.rs"), "pub fn populated() {}")?;
    let error = board
        .run_planned_check(cid.as_str(), "chk-gitlink", Some(first.summary.revision))
        .await
        .expect_err("a populated submodule must remain explicitly unsupported");
    assert_eq!(
        serde_json::to_value(error.code)?,
        "input_capture_incomplete"
    );
    assert!(error.message.contains(".repos/placeholder"));
    assert!(error.message.contains("nonempty"));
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
