use super::*;

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Covers stale authorization at persistence, observation, and dispatch boundaries followed by unlink, relink, and approval recovery"
)]
async fn linked_plan_approval_cannot_start_after_accepted_baseline_changes() -> TestResult {
    let (_tmp, orch, board, _repo_path) = setup_m2_board()?;
    let first = accept_target(
        &board,
        "baseline-one",
        0,
        None,
        product_target("Plan offline", "Schedule work"),
    )?;
    let baseline_one = first
        .accepted
        .as_ref()
        .expect("accepted baseline")
        .baseline_id
        .clone();
    let (card_id, approved_revision) = setup_schedule_card(&board).await?;
    let linked = command(
        &board,
        "link-under-baseline-one",
        first.revision,
        Some(baseline_one.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let returned = return_to_plan(
        &board,
        &card_id,
        approved_revision,
        "Bind the plan to its current product baseline",
    )
    .await?;
    let rebound_approval = approve_plan(&board, &card_id, returned.revision).await?;

    let second = accept_target(
        &board,
        "baseline-two",
        linked.revision,
        Some(&baseline_one),
        product_target("Plan offline with revised purpose", "Schedule work"),
    )?;
    assert_ne!(
        second
            .accepted
            .as_ref()
            .expect("accepted baseline")
            .baseline_id,
        baseline_one
    );
    assert_eq!(second.coverage[0].card_ids, [card_id.as_str()]);
    let after_acceptance = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: None,
    })?;
    assert_eq!(
        after_acceptance
            .plan_approval
            .as_ref()
            .map(|approval| approval.status),
        Some(WorkflowBoardApprovalStatus::Stale)
    );

    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        let claim_error = verify_task_claim_preconditions(
            &conn,
            card_id.as_str(),
            i64::try_from(rebound_approval.revision)?,
            "TSK-1",
        )
        .expect_err("the SQLite task claim must recheck product governance");
        assert!(claim_error.to_string().contains("valid Plan approval"));
        let delivery_error = approve_delivery(
            &conn,
            &ApproveDeliveryInput {
                card_id: card_id.as_str(),
                revision_id: "rev-stale-product-delivery",
                approval_id: "apr-stale-product-delivery",
                delivery_receipt_id: "delivery-stale-product",
                expected_revision: i64::try_from(rebound_approval.revision)?,
                expected_product_snapshot_digest: None,
                commit_sha: None,
                diff_digest: None,
                note: None,
                approved_by: "product-reviewer",
            },
            "2026-11-28T12:00:00Z",
        )
        .expect_err("a stale product baseline cannot commit a delivery receipt");
        assert!(
            delivery_error
                .to_string()
                .contains("current plan approval before dispatch or acceptance")
        );
    }

    let acceptance_error = board
        .record_manual_acceptance(
            &WorkflowBoardRecordManualAcceptanceInput {
                expected_procedure_digest: None,
                boundary: None,
                applicability_observation: None,
                card_id: card_id.clone(),
                expected_revision: rebound_approval.revision,
                criterion_id: "AC-01".to_owned(),
                verdict: WorkflowBoardManualAcceptanceVerdict::Pass,
                note: Some("Verified against the previous product baseline".to_owned()),
                evidence_ref: None,
                evidence_digest: None,
                expected_product_snapshot_digest: None,
            },
            "client",
        )
        .await
        .expect_err("acceptance cannot be recorded under an old product baseline");
    assert_eq!(
        acceptance_error.code,
        WorkflowBoardRequestErrorCode::PlanNotApproved
    );

    let error = start_schedule_task(&board, &card_id, rebound_approval.revision)
        .await
        .expect_err("the old baseline's approved plan must not dispatch");
    assert_eq!(error.code, WorkflowBoardRequestErrorCode::PlanNotApproved);

    let returned = return_to_plan(
        &board,
        &card_id,
        rebound_approval.revision,
        "Review the newly accepted product scope",
    )
    .await?;
    let baseline_two = second.accepted.as_ref().expect("accepted second baseline");
    let unlinked = command(
        &board,
        "unlink-after-plan-approval",
        second.revision,
        Some(baseline_two.baseline_id.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec![],
        },
    )?;
    let unlink_error = approve_plan(&board, &card_id, returned.revision)
        .await
        .expect_err("unlinking cannot erase a plan's previously approved product scope");
    assert_eq!(
        unlink_error.code,
        WorkflowBoardRequestErrorCode::PlanNotApproved
    );
    command(
        &board,
        "relink-under-baseline-two",
        unlinked.revision,
        Some(baseline_two.baseline_id.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let reapproved = approve_plan(&board, &card_id, returned.revision).await?;
    let started = start_schedule_task(&board, &card_id, reapproved.revision).await?;
    assert_eq!(started.task_id.as_deref(), Some("TSK-1"));
    Ok(())
}

#[tokio::test]
async fn stale_product_capability_blocks_reapproval_until_card_is_relinked() -> TestResult {
    let (_tmp, _orch, board, _repo_path) = setup_m2_board()?;
    let first = accept_target(
        &board,
        "stale-link-baseline-one",
        0,
        None,
        product_target("Plan offline", "Schedule work"),
    )?;
    let baseline_one = first.accepted.as_ref().expect("accepted baseline");
    let (card_id, approved_revision) = setup_schedule_card(&board).await?;
    let linked = command(
        &board,
        "stale-link-card-v1",
        first.revision,
        Some(baseline_one.baseline_id.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let returned = return_to_plan(
        &board,
        &card_id,
        approved_revision,
        "Bind the plan to its current product baseline",
    )
    .await?;
    let bound_approval = approve_plan(&board, &card_id, returned.revision).await?;
    let second = accept_target(
        &board,
        "stale-link-baseline-two",
        linked.revision,
        Some(&baseline_one.baseline_id),
        product_target("Revise offline planning", "Schedule shifts"),
    )?;
    assert_eq!(second.coverage[0].card_ids, Vec::<String>::new());
    let launch_error = start_schedule_task(&board, &card_id, bound_approval.revision)
        .await
        .expect_err("a stale product link cannot dispatch");
    assert_eq!(
        launch_error.code,
        WorkflowBoardRequestErrorCode::PlanNotApproved
    );
    let returned = return_to_plan(
        &board,
        &card_id,
        bound_approval.revision,
        "Review revised product capability",
    )
    .await?;
    let stale_link_error = approve_plan(&board, &card_id, returned.revision)
        .await
        .expect_err("stale capability links must be repaired before plan approval");
    assert_eq!(
        stale_link_error.code,
        WorkflowBoardRequestErrorCode::PlanNotApproved
    );
    let baseline_two = second.accepted.as_ref().expect("accepted second baseline");
    command(
        &board,
        "stale-link-card-v2",
        second.revision,
        Some(baseline_two.baseline_id.clone()),
        ProductTargetAction::LinkCard {
            card_id: card_id.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let reapproved = approve_plan(&board, &card_id, returned.revision).await?;
    let started = start_schedule_task(&board, &card_id, reapproved.revision).await?;
    assert_eq!(started.task_id.as_deref(), Some("TSK-1"));
    Ok(())
}

#[tokio::test]
async fn linked_execute_packet_binds_current_accepted_design() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let target = accept_target(
        &board,
        "packet-target",
        0,
        None,
        product_target("Plan offline", "Schedule"),
    )?;
    let baseline = target.accepted.ok_or("accepted target")?.baseline_id;
    let (card, revision) = setup_schedule_card(&board).await?;
    command(
        &board,
        "packet-link",
        target.revision,
        Some(baseline.clone()),
        ProductTargetAction::LinkCard {
            card_id: card.as_str().to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    )?;
    let (expected, expected_artifact_digest) = {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        accept_system_design_dependencies(&conn, &baseline, true)?;
        let accepted = legion_persistence::product_design_repo::get_design(&conn, "proj-board-1")?
            .accepted
            .ok_or("accepted design")?;
        let artifact_digest =
            legion_workflows::sha256_prefixed(&serde_json::to_vec(&accepted.content.artifacts[0])?);
        (
            serde_json::json!({"designId": accepted.design_id, "digest": accepted.digest, "baselineId": baseline}),
            artifact_digest,
        )
    };
    let returned = return_to_plan(&board, &card, revision, "Bind target").await?;
    let testing_intent = serde_json::json!({
        "behavior":"Reload the saved schedule without network access.",
        "testInterface":"Start the app with the saved schedule fixture."
    });
    let updated = Box::pin(declare_packet_testing_intent(
        &board,
        &card,
        returned.revision,
        &testing_intent,
    ))
    .await?;
    let approved = approve_plan(&board, &card, updated).await?;
    let started = start_schedule_task(&board, &card, approved.revision).await?;
    let path = std::path::Path::new(&repo)
        .join(".legion/workflows")
        .join(card.as_str())
        .join("packets")
        .join(started.stage_run_id.as_str())
        .join("packet.json");
    let frozen = std::fs::read(&path)?;
    let packet: serde_json::Value = serde_json::from_slice(&frozen)?;
    assert_eq!(packet["task"]["testingIntent"], testing_intent);
    assert_packet_method_context(&packet, approved.plan_approval.id.as_str());
    assert_packet_design_context(&packet, &expected, &expected_artifact_digest);
    assert_packet_dependency_closure(&packet, &orch)?;
    assert_packet_task_purpose(&packet);
    let brief = std::fs::read(
        path.parent()
            .ok_or("packet directory")?
            .join("execute-brief.md"),
    )?;
    assert!(
        std::str::from_utf8(&brief)?
            .contains("Frozen dispatch context: [packet.json](packet.json).")
    );
    assert!(
        std::str::from_utf8(&brief)?.contains("Reload the saved schedule without network access.")
    );
    let digest = legion_workflows::sha256_prefixed(&brief);
    assert_eq!(packet["briefDigest"], digest);
    {
        let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
        let stored: String = conn.query_row(
            "SELECT brief_digest FROM workflow_board_stage_runs WHERE id=?1",
            [started.stage_run_id.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(stored, digest);
    }
    let resumed = start_schedule_task(&board, &card, started.revision).await?;
    assert_eq!(resumed.stage_run_id, started.stage_run_id);
    assert_eq!(std::fs::read(&path)?, frozen);
    assert_eq!(
        std::fs::read(
            path.parent()
                .ok_or("packet directory")?
                .join("execute-brief.md")
        )?,
        brief
    );
    Ok(())
}
