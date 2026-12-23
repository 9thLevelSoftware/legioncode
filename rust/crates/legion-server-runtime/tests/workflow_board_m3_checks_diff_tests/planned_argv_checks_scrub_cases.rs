use super::*;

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
            complete_without_changes: None,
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
