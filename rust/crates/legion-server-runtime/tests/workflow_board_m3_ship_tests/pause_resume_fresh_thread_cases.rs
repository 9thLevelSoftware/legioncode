use super::*;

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
