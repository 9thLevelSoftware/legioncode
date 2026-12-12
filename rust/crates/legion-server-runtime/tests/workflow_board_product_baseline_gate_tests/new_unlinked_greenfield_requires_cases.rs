use super::*;

#[tokio::test]
async fn new_unlinked_greenfield_requires_design_while_legacy_card_remains_eligible() -> TestResult
{
    use legion_persistence::workflow_board_repo::get_card_planning_detail;
    use legion_persistence::workflow_board_repo::product_governance::validate_greenfield_system_design;

    let (_tmp, orch, board, _) = setup_m2_board()?;
    let (legacy, revision) = setup_schedule_card(&board).await?;
    let created = board.create_card(&serde_json::from_value(serde_json::json!({
        "projectId":"proj-board-1", "title":"New greenfield product", "brief":"Build an offline scheduling tool",
        "intakeGoal":"greenfield", "sourceType":"idea"
    }))?)?;
    let planning = {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        assert!(conn.query_row(
            "SELECT system_design_required FROM workflow_board_cards WHERE card_id = ?1",
            [created.summary.card_id.as_str()],
            |row| row.get::<_, bool>(0)
        )?);
        assert!(!conn.query_row(
            "SELECT system_design_required FROM workflow_board_cards WHERE card_id = ?1",
            [legacy.as_str()],
            |row| row.get::<_, bool>(0)
        )?);
        conn.execute(
            "UPDATE workflow_board_cards SET intake_goal='greenfield' WHERE card_id=?1",
            [legacy.as_str()],
        )?;
        verify_task_claim_preconditions(&conn, legacy.as_str(), i64::try_from(revision)?, "TSK-1")?;
        conn.execute(
            "UPDATE workflow_board_cards SET system_design_required = 1 WHERE card_id = ?1",
            [legacy.as_str()],
        )?;
        conn.execute("UPDATE workflow_board_plan_designs SET strategy = 'risk-first', strategy_metadata_json = ?2 WHERE card_id = ?1", rusqlite::params![legacy.as_str(), r#"{"uncertainty":"Does offline persistence survive restart?","probeTaskId":"TSK-1"}"#])?;
        let undeclared_check =
        verify_task_claim_preconditions(&conn, legacy.as_str(), i64::try_from(revision)?, "TSK-1")
            .expect_err("A risk-first label without an exact probe Check does not authorize pre-Design construction");
        assert!(undeclared_check.to_string().contains("Open Design"));
        conn.execute(
            "UPDATE workflow_board_cards SET system_design_required = 0 WHERE card_id = ?1",
            [legacy.as_str()],
        )?;
        let planning = get_card_planning_detail(&conn, created.summary.card_id.as_str())?;
        let blocked = validate_greenfield_system_design(&conn, &planning, "TSK-1").expect_err(
        "a new explicit greenfield card requires accepted Design even before capability linkage",
    );
        assert!(blocked.to_string().contains("Open Design"));
        planning
    };
    Box::pin(assert_exact_pre_design_probe(
        &board, &orch, &legacy, revision,
    ))
    .await?;
    let target = accept_target(
        &board,
        "unlinked-new-target",
        0,
        None,
        product_target("Plan offline", "Schedule"),
    )?;
    let baseline = target.accepted.ok_or("accepted product")?.baseline_id;
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    let binding = legion_persistence::workflow_board_repo::product_governance::current_product_governance_binding(&conn, created.summary.card_id.as_str())?.ok_or("new unlinked card must bind product")?;
    assert_eq!(binding.baseline_id, baseline);
    assert!(validate_greenfield_system_design(&conn, &planning, "TSK-1").is_err());
    accept_system_design(&conn, &baseline)?;
    validate_greenfield_system_design(&conn, &planning, "TSK-1")?;
    Ok(())
}

#[tokio::test]
async fn linked_greenfield_construction_requires_current_system_design() -> TestResult {
    let (_tmp, orch, board, _) = setup_m2_board()?;
    let target = accept_target(
        &board,
        "design-target",
        0,
        None,
        product_target("Plan offline", "Schedule"),
    )?;
    let baseline = target.accepted.ok_or("missing target")?.baseline_id;
    let (card_id, revision) = setup_schedule_card(&board).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET intake_goal = 'greenfield' WHERE card_id = ?1",
            [card_id.as_str()],
        )?;
        verify_task_claim_preconditions(
            &conn,
            card_id.as_str(),
            i64::try_from(revision)?,
            "TSK-1",
        )?;
    }
    let linked = command(
        &board,
        "link-design",
        target.revision,
        Some(baseline.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let returned =
        return_to_plan(&board, &card_id, revision, "Bind greenfield construction").await?;
    let approved = approve_plan(&board, &card_id, returned.revision).await?;
    let blocked = start_schedule_task(&board, &card_id, approved.revision)
        .await
        .expect_err("linked greenfield construction requires accepted system design");
    assert_eq!(
        blocked.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert!(blocked.message.contains("Open Design"));
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        conn.execute("UPDATE workflow_board_plan_designs SET strategy = 'risk-first', strategy_metadata_json = ?2 WHERE card_id = ?1",
            rusqlite::params![card_id.as_str(), r#"{"uncertainty":"Does offline persistence survive restart?","probeTaskId":"TSK-1"}"#])?;
        let unbound_probe = verify_task_claim_preconditions(
            &conn,
            card_id.as_str(),
            i64::try_from(approved.revision)?,
            "TSK-1",
        )
        .expect_err("a risk label alone cannot authorize this linked task before Design");
        assert!(unbound_probe.to_string().contains("Open Design"));
        conn.execute("UPDATE workflow_board_plan_designs SET strategy = 'outcomes', strategy_metadata_json = '{}' WHERE card_id = ?1", [card_id.as_str()])?;
        accept_system_design(&conn, &baseline)?;
        verify_task_claim_preconditions(
            &conn,
            card_id.as_str(),
            i64::try_from(approved.revision)?,
            "TSK-1",
        )?;
    }
    let changed = accept_target(
        &board,
        "design-target-change",
        linked.revision,
        Some(&baseline),
        product_target("Plan revised trips", "Schedule"),
    )?;
    let next_baseline = changed.accepted.ok_or("updated baseline")?.baseline_id;
    command(
        &board,
        "relink-design",
        changed.revision,
        Some(next_baseline),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let returned = return_to_plan(
        &board,
        &card_id,
        approved.revision,
        "Reapprove revised product",
    )
    .await?;
    let approved = approve_plan(&board, &card_id, returned.revision).await?;
    let blocked = start_schedule_task(&board, &card_id, approved.revision)
        .await
        .expect_err("design accepted for a previous target cannot unlock construction");
    assert_eq!(
        blocked.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    Ok(())
}

#[tokio::test]
async fn changed_product_links_stale_plan_and_evidence_but_reordered_links_do_not() -> TestResult {
    let (_tmp, orch, board, _repo) = setup_m2_board()?;
    let mut target = product_target("Plan offline", "Schedule work");
    let mut second = target.capabilities[0].clone();
    second.id = "export".to_owned();
    second.title = "Export the schedule".to_owned();
    target.capabilities.push(second);
    let product = accept_target(&board, "link-change-baseline", 0, None, target)?;
    let baseline = product.accepted.expect("accepted baseline").baseline_id;
    let (card_id, card_revision) = setup_schedule_card(&board).await?;
    let link = |id, revision, ids: &[&str]| {
        command(
            &board,
            id,
            revision,
            Some(baseline.clone()),
            ProductTargetAction::LinkCard {
                card_id: card_id.as_str().to_owned(),
                capability_ids: ids.iter().map(|&id| id.to_owned()).collect(),
            },
        )
    };
    let detail = || {
        board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: card_id.clone(),
            project_id: None,
        })
    };
    let linked = link("link-initial", product.revision, &["export", "schedule"])?;
    assert_eq!(
        detail()?.plan_approval.expect("previous plan").status,
        WorkflowBoardApprovalStatus::Stale
    );
    let returned = return_to_plan(
        &board,
        &card_id,
        card_revision,
        "Review linked product scope",
    )
    .await?;
    let approved = approve_plan(&board, &card_id, returned.revision).await?;
    let observed = board
        .record_manual_acceptance(
            &WorkflowBoardRecordManualAcceptanceInput {
                expected_procedure_digest: None,
                boundary: None,
                applicability_observation: None,
                card_id: card_id.clone(),
                expected_revision: approved.revision,
                criterion_id: "AC-01".to_owned(),
                verdict: WorkflowBoardManualAcceptanceVerdict::Pass,
                note: Some("Schedule is saved".to_owned()),
                evidence_ref: None,
                evidence_digest: None,
                expected_product_snapshot_digest: None,
            },
            "product-reviewer",
        )
        .await?;
    let evidence_status = || -> Result<String, Box<dyn std::error::Error>> {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        Ok(conn.query_row("SELECT status FROM workflow_board_ac_evidence WHERE card_id = ?1 AND criterion_id = 'AC-01'", [card_id.as_str()], |row| row.get(0))?)
    };
    assert_eq!(evidence_status()?, "pass");

    let reordered = link(
        "link-reordered",
        linked.revision,
        &["schedule", "export", "export"],
    )?;
    assert_eq!(
        detail()?.plan_approval.expect("current plan").status,
        WorkflowBoardApprovalStatus::Valid
    );
    assert_eq!(evidence_status()?, "pass");

    let narrowed = link("link-narrowed", reordered.revision, &["schedule"])?;
    let stale = detail()?;
    assert_eq!(stale.summary.revision, observed.revision);
    assert_eq!(
        stale.plan_approval.expect("stale plan").status,
        WorkflowBoardApprovalStatus::Stale
    );
    assert_eq!(evidence_status()?, "stale");
    let _detached = link("link-detached", narrowed.revision, &[])?;
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    let error = validate_current_plan_product_governance(&conn, card_id.as_str())
        .expect_err("detaching must not erase previously governed plan history");
    assert!(error.to_string().contains("relink"));
    Ok(())
}

#[tokio::test]
async fn active_execute_attempt_cannot_complete_under_an_invalidated_plan() -> TestResult {
    let (_tmp, _orch, board, repo) = setup_m2_board()?;
    let first = accept_target(
        &board,
        "running-baseline-one",
        0,
        None,
        product_target("Plan offline", "Schedule work"),
    )?;
    let baseline = first.accepted.expect("accepted baseline").baseline_id;
    let (card_id, revision) = setup_schedule_card(&board).await?;
    let linked = command(
        &board,
        "link-running",
        first.revision,
        Some(baseline.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let returned = return_to_plan(&board, &card_id, revision, "Bind the approved plan").await?;
    let approved = approve_plan(&board, &card_id, returned.revision).await?;
    let started = start_schedule_task(&board, &card_id, approved.revision).await?;
    let source = std::path::Path::new(&repo).join("src");
    std::fs::create_dir_all(&source)?;
    let edited = source.join("schedule.rs");
    std::fs::write(&edited, "work produced by the original attempt")?;
    accept_target(
        &board,
        "running-baseline-two",
        linked.revision,
        Some(&baseline),
        product_target("Revise the product scope", "Schedule work"),
    )?;
    let settled = board
        .complete_task_from_stage(
            card_id.as_str(),
            started.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        settled.task_executions[0].status,
        WorkflowBoardTaskStatus::Blocked
    );
    assert!(
        settled
            .summary
            .blocker_summary
            .as_deref()
            .is_some_and(|reason| reason.contains("Plan approval"))
    );
    assert_eq!(
        std::fs::read_to_string(edited)?,
        "work produced by the original attempt"
    );
    Ok(())
}
