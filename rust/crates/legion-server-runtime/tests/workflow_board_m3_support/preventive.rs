use super::*;
use serde_json::json;

#[tokio::test]
async fn required_network_denial_blocks_unconfined_checks_and_provider_effects() -> TestResult {
    let (tmp, orch, board, repo) = setup_m2_board()?;
    let root = Path::new(&repo);
    let marker = tmp.path().join("UNCONFINED_EXECUTED");
    fs::write(
        root.join("network_probe.mjs"),
        "import {writeFileSync} from 'node:fs'; writeFileSync(process.argv[2],'executed');",
    )?;
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("task", vec!["network_probe.mjs"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "exact-check".into(),
            argv: vec![
                "node".into(),
                "network_probe.mjs".into(),
                marker.to_string_lossy().into_owned(),
            ],
            criterion_id: None,
            description: None,
        }],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Observe output"}),
        )?],
    ))
    .await?;
    let updated = board.update_plan(&serde_json::from_value(json!({"cardId":cid,"expectedRevision":revision,"requiredPreventiveControls":[{"control":"networkDenied","stage":"check","checkId":"exact-check"},{"control":"networkDenied","stage":"execute"},{"control":"networkDenied","stage":"review"}]}))?).await?;
    let older = board
        .update_plan(&serde_json::from_value(
            json!({"cardId":cid,"expectedRevision":updated.revision}),
        )?)
        .await?;
    assert_eq!(
        older
            .card
            .plan
            .as_ref()
            .and_then(|plan| plan.required_preventive_controls.as_ref())
            .map(Vec::len),
        Some(3)
    );
    let approved = board
        .approve_plan(
            &serde_json::from_value(json!({"cardId":cid,"expectedRevision":older.revision}))?,
            "Owner",
        )
        .await?;
    let before = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let error = board
        .run_planned_check(cid.as_str(), "exact-check", Some(approved.revision))
        .await
        .expect_err("generic direct command cannot prevent network access");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert!(error.message.contains("networkDenied"));
    Box::pin(assert_provider_routes_denied(
        &board,
        &cid,
        approved.revision,
    ))
    .await?;
    let retry = board.retry_step(&serde_json::from_value(json!({"cardId":cid,"expectedRevision":approved.revision,"stepKind":"check","targetId":"exact-check"}))?).await.expect_err("public retry must reject before mutating revision");
    assert!(retry.message.contains("networkDenied"));
    let after = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(before.summary.revision, after.summary.revision);
    assert!(
        after
            .check_receipts
            .iter()
            .all(|receipt| receipt.id.is_none())
    );
    assert!(!marker.exists());
    assert_no_effects(&orch, cid.as_str())?;
    let cleared=board.update_plan(&serde_json::from_value(json!({"cardId":cid,"expectedRevision":after.summary.revision,"requiredPreventiveControls":[]}))?).await?;
    let unapproved = board
        .run_planned_check(cid.as_str(), "exact-check", Some(cleared.revision))
        .await
        .expect_err("explicit removal still needs current Plan approval");
    assert!(unapproved.message.contains("current Plan approval"));
    assert!(!marker.exists());
    let approved = board
        .approve_plan(
            &serde_json::from_value(json!({"cardId":cid,"expectedRevision":cleared.revision}))?,
            "Owner",
        )
        .await?;
    board
        .run_planned_check(cid.as_str(), "exact-check", Some(approved.revision))
        .await?;
    assert!(marker.exists());
    Ok(())
}

fn assert_no_effects(orch: &legion_orchestrator::Orchestrator, card: &str) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [card],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1",
            [card],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_planned_check_claims WHERE card_id=?1",
            [card],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'",[],|row|row.get::<_,u64>(0))?,0);
    Ok(())
}

async fn assert_provider_routes_denied(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    for stage in ["execute", "review"] {
        let input = serde_json::from_value(
            json!({"cardId":cid,"expectedRevision":revision,"stage":stage,"taskId":"task","acknowledgeUnsupportedPolicies":true,"runtimeMode":"full-access"}),
        )?;
        let error = board
            .start_stage(&input)
            .await
            .expect_err("acknowledgement and provider prompts cannot prevent network access");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::InvalidStageTransition
        );
        assert!(error.message.contains("networkDenied"));
    }
    Ok(())
}
