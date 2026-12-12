use super::*;

#[tokio::test]
async fn hardened_sandbox_requirement_is_not_satisfied_by_acknowledgement() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let cli = copy_ready_cli_fixture(Path::new(&root))?;
    let config = cli.join("config.yaml");
    fs::write(
        &config,
        fs::read_to_string(&config)?.replace("requireHardened: false", "requireHardened: true"),
    )?;
    let applied = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id: ProjectId::new("proj-board-1")?,
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: Some(true),
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: Some(RuntimeMode::FullAccess),
        interaction_mode: None,
        workspace_strategy: None,
    })?;
    let error = board
        .start_stage(&execute_input(&applied.card_id, 1, Some(true)))
        .await
        .expect_err("acknowledgement cannot supply a missing hardened sandbox");
    assert!(error.message.contains("requireHardened"));
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1",
            [applied.card_id.as_str()],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}

#[tokio::test]
async fn start_stage_execute_claims_cli_todo_task_and_guards_stale_or_native() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    copy_ready_cli_fixture(repo_path)?;
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: None,
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: Some(RuntimeMode::FullAccess),
        interaction_mode: None,
        workspace_strategy: None,
    })?;
    let card_id = applied.card_id.clone();

    let started = board
        .start_stage(&execute_input(&card_id, 1, Some(true)))
        .await?;
    assert_eq!(started.task_id.as_deref(), Some("TSK-0002"));
    assert!(started.run_id.is_some());
    assert!(!started.resumed);
    let assurance = started
        .effective_assurance
        .as_ref()
        .ok_or("missing assurance")?;
    assert_eq!(assurance.runtime_mode, Some(RuntimeMode::FullAccess));
    assert_eq!(
        assurance.provider_instance_id.as_deref(),
        Some(replay_model().instance_id.as_str())
    );
    assert!(assurance.provider_version.is_none());
    let value = serde_json::to_value(assurance)?;
    assert_eq!(value["assessment"], "resolvedLaunch");
    assert!(
        value["controls"]
            .as_array()
            .ok_or("controls")?
            .iter()
            .any(|entry| entry["control"] == "filesystemConfinement"
                && entry["assurance"] == "unknown")
    );

    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: None,
    })?;
    let profiles = detail
        .assurance_profiles
        .as_ref()
        .ok_or("missing refresh assurance")?;
    assert!(profiles.len() <= 3);
    assert!(
        profiles
            .iter()
            .all(|profile| !profile.limitations.is_empty()
                && serde_json::to_value(profile)
                    .is_ok_and(|value| value["assessment"] == "currentRoute"))
    );
    let tsk2 = detail
        .tasks
        .iter()
        .find(|t| t.task_id == "TSK-0002")
        .ok_or("missing TSK-0002")?;
    assert_eq!(tsk2.status, Some(WorkflowBoardTaskStatus::InProgress));
    let (active_sr, sr_status): (Option<String>, String) = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let active_sr: Option<String> = conn.query_row(
            "SELECT active_stage_run_id FROM workflow_board_tasks WHERE card_id = ?1 AND task_id = 'TSK-0002'",
            [card_id.as_str()],
            |r| r.get(0),
        )?;
        let sr_status: String = conn.query_row(
            "SELECT status FROM workflow_board_stage_runs WHERE id = ?1",
            [started.stage_run_id.as_str()],
            |r| r.get(0),
        )?;
        (active_sr, sr_status)
    };
    assert_eq!(active_sr.as_deref(), Some(started.stage_run_id.as_str()));
    assert_eq!(sr_status, "running");

    Box::pin(assert_stale_cli_plan_blocks_before_run(
        &orch, &board, repo_path,
    ))
    .await?;
    Box::pin(assert_native_card_blocks_before_run(
        &orch, &board, project_id,
    ))
    .await?;
    Ok(())
}

#[tokio::test]
async fn external_deliverable_tampering_blocks_cli_start_stage_execute_with_zero_runs() -> TestResult
{
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let parent = Path::new(&repo_str).parent().expect("parent");
    for (slug, rel, spec_stale) in [
        ("plan", "plan.md", false),
        ("task", "tasks/TSK-0002.md", false),
        ("design", "design.md", false),
        ("spec", "spec.md", true),
    ] {
        Box::pin(assert_tampered_cli_deliverable_blocks_execute(
            &orch, &board, parent, slug, rel, spec_stale,
        ))
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn return_for_revision_on_cli_card_stales_historical_approvals_and_allows_reapproval()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    copy_ready_cli_fixture(Path::new(&repo_str))?;
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id,
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: None,
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
        workspace_strategy: None,
    })?;
    let cid = applied.card_id.clone();

    let ret_plan = board
        .return_for_revision(&WorkflowBoardReturnForRevisionInput {
            card_id: cid.clone(),
            expected_revision: 1,
            target_stage: WorkflowBoardReturnTargetStage::Plan,
            reason: "Revise CLI plan".to_owned(),
        })
        .await?;
    assert_eq!(ret_plan.stage, WorkflowBoardStage::Plan);
    assert_eq!(
        ret_plan.plan_approval.as_ref().map(|a| a.status),
        Some(WorkflowBoardApprovalStatus::Stale)
    );
    assert_eq!(
        ret_plan.spec_approval.as_ref().map(|a| a.status),
        Some(WorkflowBoardApprovalStatus::Historical)
    );

    let ret_spec = board
        .return_for_revision(&WorkflowBoardReturnForRevisionInput {
            card_id: cid.clone(),
            expected_revision: ret_plan.revision,
            target_stage: WorkflowBoardReturnTargetStage::Spec,
            reason: "Revise CLI spec".to_owned(),
        })
        .await?;
    assert_eq!(ret_spec.stage, WorkflowBoardStage::Spec);
    assert_eq!(
        ret_spec.spec_approval.as_ref().map(|a| a.status),
        Some(WorkflowBoardApprovalStatus::Stale)
    );
    assert_eq!(
        ret_spec.plan_approval.as_ref().map(|a| a.status),
        Some(WorkflowBoardApprovalStatus::Stale)
    );

    Box::pin(reapprove_spec_and_plan_after_return(
        &board,
        &cid,
        ret_spec.revision,
        ret_spec.card.spec.spec_digest.clone(),
    ))
    .await
}
