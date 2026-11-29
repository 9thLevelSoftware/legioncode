#![forbid(unsafe_code)]

#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::workflow_board::product::{
    ProductTargetAction, ProductTargetCommandInput, ProductTargetContent,
};
use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardApprovalStatus, WorkflowBoardEvidenceMethod,
    WorkflowBoardGetCardInput, WorkflowBoardManualAcceptanceVerdict,
    WorkflowBoardRecordManualAcceptanceInput, WorkflowBoardRequestErrorCode,
    WorkflowBoardStageRunStage, WorkflowBoardStartStageInput, WorkflowBoardTaskStatus,
};
use legion_persistence::workflow_board_repo::product_governance::validate_current_plan_product_governance;
use legion_persistence::workflow_board_repo::types_m3::ApproveDeliveryInput;
use legion_persistence::workflow_board_repo::{approve_delivery, verify_task_claim_preconditions};
use legion_server_runtime::ProjectWorkflowBoardService;
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

fn product_target(purpose: &str, capability_title: &str) -> ProductTargetContent {
    serde_json::from_value(serde_json::json!({
        "title": "Offline planner",
        "purpose": purpose,
        "users": ["Field staff"],
        "outcomes": ["Schedule work offline"],
        "constraints": ["Works without network"],
        "exclusions": ["Billing"],
        "finishConditions": ["Users can schedule offline"],
        "capabilities": [{
            "id": "schedule",
            "title": capability_title,
            "outcome": "A persistent local plan"
        }],
        "journeys": [{
            "id": "schedule-shift",
            "title": "Schedule a shift",
            "actor": "Field staff",
            "trigger": "A shift begins",
            "steps": ["Schedule tasks"],
            "successfulOutcome": "Tasks are saved",
            "failurePaths": ["Retry the local write"],
            "capabilityIds": ["schedule"]
        }],
        "requirements": [{
            "id": "offline-save",
            "capabilityId": "schedule",
            "statement": "Save the schedule offline",
            "expectedObservation": "The schedule reloads without network access"
        }]
    }))
    .expect("valid product target fixture")
}

async fn setup_schedule_card(
    board: &ProjectWorkflowBoardService,
) -> Result<(WorkflowCardId, u64), Box<dyn std::error::Error>> {
    Box::pin(setup_approved_m3_card(
        board,
        None,
        vec![m3_task("TSK-1", vec!["src/schedule.rs"], vec![], &[])],
        vec![],
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Manual,
            check_ids: None,
            command: None,
            procedure: Some("Inspect the saved schedule".to_owned()),
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await
}

async fn return_to_plan(
    board: &ProjectWorkflowBoardService,
    card_id: &WorkflowCardId,
    revision: u64,
    reason: &str,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardReturnForRevisionResult,
    legion_contracts::workflow_board::WorkflowBoardRequestError,
> {
    board
        .return_for_revision(
            &legion_contracts::workflow_board::WorkflowBoardReturnForRevisionInput {
                card_id: card_id.clone(),
                expected_revision: revision,
                target_stage:
                    legion_contracts::workflow_board::WorkflowBoardReturnTargetStage::Plan,
                reason: reason.to_owned(),
            },
        )
        .await
}

async fn approve_plan(
    board: &ProjectWorkflowBoardService,
    card_id: &WorkflowCardId,
    revision: u64,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardApprovePlanResult,
    legion_contracts::workflow_board::WorkflowBoardRequestError,
> {
    board
        .approve_plan(
            &legion_contracts::workflow_board::WorkflowBoardApprovePlanInput {
                card_id: card_id.clone(),
                expected_revision: revision,
                expected_spec_digest: None,
                expected_plan_digest: None,
            },
            "product-reviewer",
        )
        .await
}

async fn start_schedule_task(
    board: &ProjectWorkflowBoardService,
    card_id: &WorkflowCardId,
    revision: u64,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardStartStageResult,
    legion_contracts::workflow_board::WorkflowBoardRequestError,
> {
    board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: card_id.clone(),
            expected_revision: revision,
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
}

fn command(
    board: &ProjectWorkflowBoardService,
    command_id: &str,
    expected_revision: u64,
    expected_baseline_id: Option<String>,
    action: ProductTargetAction,
) -> Result<
    legion_contracts::workflow_board::product::ProductTargetSnapshot,
    legion_contracts::workflow_board::product::ProductTargetRequestError,
> {
    board.apply_product_target_command(
        "product-reviewer",
        "session-product-review",
        ProductTargetCommandInput {
            command_id: command_id.to_owned(),
            project_id: ProjectId::new("proj-board-1").expect("valid project ID"),
            expected_revision,
            expected_baseline_id,
            action,
        },
    )
}

fn accept_target(
    board: &ProjectWorkflowBoardService,
    command_prefix: &str,
    revision: u64,
    current_baseline_id: Option<&str>,
    target: ProductTargetContent,
) -> Result<
    legion_contracts::workflow_board::product::ProductTargetSnapshot,
    Box<dyn std::error::Error>,
> {
    let draft = command(
        board,
        &format!("{command_prefix}-save"),
        revision,
        current_baseline_id.map(str::to_owned),
        ProductTargetAction::SaveDraft { target },
    )?;
    let draft_revision = draft.draft.expect("saved draft");
    let submitted = command(
        board,
        &format!("{command_prefix}-submit"),
        draft.revision,
        current_baseline_id.map(str::to_owned),
        ProductTargetAction::SubmitDraft {
            baseline_id: draft_revision.baseline_id.clone(),
        },
    )?;
    command(
        board,
        &format!("{command_prefix}-accept"),
        submitted.revision,
        current_baseline_id.map(str::to_owned),
        ProductTargetAction::AcceptBaseline {
            baseline_id: draft_revision.baseline_id,
            digest: draft_revision.digest,
        },
    )
    .map_err(Into::into)
}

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

async fn assert_exact_pre_design_probe(
    board: &ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &WorkflowCardId,
    revision: u64,
) -> TestResult {
    let plan = serde_json::from_value(serde_json::json!({
        "cardId":card,"expectedRevision":revision,"strategy":"risk-first",
        "strategyMetadata":{
            "uncertainty":"Does offline storage survive reload?",
            "probeTaskId":"TSK-1","dependentTaskIds":["TSK-2"],
            "probeExitCriterion":{"checkId":"local-probe","expectedExitCode":0}
        },
        "tasks":[
          {"taskId":"TSK-1","title":"Inspect offline storage","filesAllowed":["probes/offline.ts"],"filesForbidden":[],"expectedArtifacts":[],"verificationCommands":[["git","status"]],"testingMethod":"existing-checks"},
          {"taskId":"TSK-2","title":"Write the schedule feature","filesAllowed":["src/schedule.rs"],"filesForbidden":[],"expectedArtifacts":[],"blockedBy":["TSK-1"],"testingMethod":"existing-checks"}
        ],
        "checks":[{"id":"local-probe","ownerTaskId":"TSK-1","argv":["git","status"]}]
    }))?;
    let updated = Box::pin(board.update_plan(&plan)).await?;
    let approved = approve_plan(board, card, updated.revision).await?;
    let conn = orch.sink().db().lock().map_err(|_| "database lock")?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required = 1 WHERE card_id = ?1",
        [card.as_str()],
    )?;
    verify_task_claim_preconditions(
        &conn,
        card.as_str(),
        i64::try_from(approved.revision)?,
        "TSK-1",
    )?;
    let dependent = verify_task_claim_preconditions(
        &conn,
        card.as_str(),
        i64::try_from(approved.revision)?,
        "TSK-2",
    )
    .expect_err("A valid bounded probe does not authorize pre-Design construction work");
    assert!(dependent.to_string().contains("Open Design"));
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

fn accept_system_design(conn: &rusqlite::Connection, baseline: &str) -> TestResult {
    accept_system_design_dependencies(conn, baseline, false)
}

fn accept_system_design_dependencies(
    conn: &rusqlite::Connection,
    baseline: &str,
    dependencies: bool,
) -> TestResult {
    use legion_persistence::product_design_repo::apply_design_command;
    let project = "proj-board-1";
    let command = |id: &str, revision, action: serde_json::Value| {
        let input = serde_json::from_value(serde_json::json!({
            "commandId": id, "projectId": project, "expectedRevision": revision,
            "expectedBaselineId": baseline, "action": action,
        }))?;
        apply_design_command(conn, &input, "reviewer", "session", "2026-11-28T22:00:00Z")
    };
    let mut action = serde_json::json!({ "type":"saveDraft", "content": {
    "title":"Offline schedule system", "areas": (["product","ux","domain","architecture","interfaces","quality","operations"].map(|area| serde_json::json!({
            "area":area,"disposition":"required","rationale":"Needed for offline scheduling","sourceRefs":["intent:offline-save"],"artifactIds":["system"]
    }))), "artifacts":[{"id":"system","title":"Schedule lifecycle","kind":"document","content":"A field worker saves tasks offline through an atomic local transaction. Failed writes preserve the draft and retry after storage recovers. Reload reads committed state.","requirementIds":["offline-save"],"sourceRefs":["intent:offline-save"]}]
    }});
    if dependencies {
        action["content"]["artifacts"][0]["dependsOnArtifactIds"] =
            serde_json::json!(["authorization", "ownership"]);
        for (id, edges) in [
            ("authorization", vec!["ownership"]),
            ("ownership", vec![]),
            ("unrelated", vec![]),
        ] {
            action["content"]["artifacts"].as_array_mut().ok_or("artifacts")?.push(serde_json::json!({
                "id":id,"title":id,"kind":"document","content":"Accepted exact shared ownership and authorization boundary",
                "requirementIds":[],"sourceRefs":[format!("baseline:{baseline}")],"dependsOnArtifactIds":edges
            }));
            action["content"]["areas"][0]["artifactIds"]
                .as_array_mut()
                .ok_or("area artifacts")?
                .push(serde_json::json!(id));
        }
        let mut missing = action.clone();
        missing["content"]["artifacts"][0]["dependsOnArtifactIds"] =
            serde_json::json!(["foreign-design:authorization"]);
        assert!(command("reject-foreign-design-dependency", 0, missing).is_err());
    }
    let saved = command("design", 0, action)?;
    let draft = saved.draft.ok_or("design draft")?;
    let submitted = command(
        "submit-design",
        saved.revision,
        serde_json::json!({"type":"submitDraft","designId":draft.design_id}),
    )?;
    let reviewed = command(
        "review-design",
        submitted.revision,
        serde_json::json!({"type":"recordReview","designId":draft.design_id,"digest":draft.digest,"review":{
            "scope":"Offline lifecycle","procedure":"Compare system behavior and persistence recovery to accepted intent","findings":[],"limitations":"Design only; implementation evidence is pending"
        }}),
    )?;
    command(
        "accept-design",
        reviewed.revision,
        serde_json::json!({"type":"acceptDesign","designId":draft.design_id,"digest":draft.digest}),
    )?;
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

fn assert_packet_dependency_closure(
    packet: &serde_json::Value,
    orchestrator: &legion_orchestrator::Orchestrator,
) -> TestResult {
    let context = &packet["acceptedDesignContext"];
    let artifacts = context["artifacts"].as_array().ok_or("frozen artifacts")?;
    assert_eq!(
        artifacts
            .iter()
            .map(|row| row["id"].as_str().ok_or("artifact ID"))
            .collect::<Result<Vec<_>, _>>()?,
        ["system", "authorization", "ownership"]
    );
    assert_eq!(
        context["dependencyArtifactIds"],
        serde_json::json!(["authorization", "ownership"])
    );
    assert_eq!(
        artifacts[0]["dependsOnArtifactIds"],
        serde_json::json!(["authorization", "ownership"])
    );
    assert_eq!(
        artifacts[1]["dependsOnArtifactIds"],
        serde_json::json!(["ownership"])
    );
    let conn = orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "database lock")?;
    let accepted = legion_persistence::product_design_repo::get_design(&conn, "proj-board-1")?
        .accepted
        .ok_or("accepted Design")?;
    for frozen in artifacts {
        let original = accepted
            .content
            .artifacts
            .iter()
            .find(|artifact| Some(artifact.id.as_str()) == frozen["id"].as_str())
            .ok_or("exact accepted artifact")?;
        assert_eq!(
            frozen["artifactDigest"],
            legion_workflows::sha256_prefixed(&serde_json::to_vec(original)?)
        );
    }
    assert!(!context.to_string().contains("unrelated"));
    Ok(())
}

fn assert_packet_design_context(
    packet: &serde_json::Value,
    expected: &serde_json::Value,
    expected_artifact_digest: &str,
) {
    assert_eq!(&packet["acceptedDesign"], expected);
    let design = &packet["acceptedDesignContext"];
    let artifact = &design["artifacts"][0];
    assert_eq!(artifact["id"], "system");
    assert_eq!(artifact["artifactDigest"], expected_artifact_digest);
    assert_eq!(
        artifact["sourceRefs"],
        serde_json::json!(["intent:offline-save"])
    );
    assert_eq!(
        design["requirementIds"],
        serde_json::json!(["offline-save"])
    );
    assert_eq!(design["sourceBindingScope"], "acceptedDesignRevision");
}

fn assert_packet_task_purpose(packet: &serde_json::Value) {
    let context = &packet["taskContext"];
    assert_eq!(
        context["asOf"]["planApprovalId"],
        packet["planApproval"]["id"]
    );
    assert_eq!(context["taskCriteria"]["items"][0]["id"], "AC-01");
    assert_eq!(
        context["taskCriteria"]["items"][0]["text"],
        "Criterion AC-01"
    );
    assert_eq!(
        context["requirements"]["scope"],
        "cardLinkedCapabilityRequirements"
    );
    assert_eq!(context["requirements"]["items"][0]["id"], "offline-save");
    assert_eq!(
        context["requirements"]["items"][0]["statement"],
        "Save the schedule offline"
    );
    assert_eq!(
        context["requirements"]["items"][0]["expectedObservation"],
        "The schedule reloads without network access"
    );
    assert_eq!(
        context["capabilityOutcomes"]["items"][0]["outcome"],
        "A persistent local plan"
    );
    assert_eq!(context["sourceReferences"]["items"][0], "README.md");
    assert_eq!(context["nonGoals"]["items"][0], "Billing");
    assert_eq!(
        context["taskBehavior"]["items"][0]["behavior"],
        "Reload the saved schedule without network access."
    );
    assert_eq!(
        packet["stopRecovery"]["cancellation"]["terminationGuaranteed"],
        false
    );
    assert_eq!(
        packet["stopRecovery"]["uncertainOutcome"]["automaticRetryAllowed"],
        false
    );
}

async fn declare_packet_testing_intent(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    revision: u64,
    testing_intent: &serde_json::Value,
) -> Result<u64, Box<dyn std::error::Error>> {
    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card.clone(),
        project_id: Some(ProjectId::new("proj-board-1")?),
    })?;
    let mut tasks = serde_json::to_value(detail.tasks)?;
    tasks[0]["testingIntent"] = testing_intent.clone();
    let args = serde_json::from_value(serde_json::json!({
        "cardId":card,"expectedRevision":revision,"tasks":tasks,
        "acMappings":[],
        "acceptanceMethodCatalog":[{"criterionId":"AC-01","methods":[
            packet_method("task-inspection", &["TSK-1"]),
            packet_method("separate-observer", &[])
        ]}]
    }))?;
    let updated = Box::pin(board.update_plan(&args)).await?;
    Ok(updated.revision)
}

fn packet_method(id: &str, tasks: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "id":id,"kind":"manual","taskIds":tasks,
        "mapping":{"criterionId":"AC-01","method":"manual","acceptanceProcedure":{
            "id":id,"procedure":"Inspect the saved schedule.",
            "expectedObservation":{"kind":"observation","text":"The schedule is still available."},
            "phase":"preDelivery","boundary":"real","fixtures":[]
        }}
    })
}

fn assert_packet_method_context(packet: &serde_json::Value, plan_approval_id: &str) {
    let methods = &packet["taskAcceptanceChoices"];
    assert_eq!(methods["planApprovalId"], plan_approval_id);
    assert!(
        methods["catalogDigest"]
            .as_str()
            .is_some_and(|id| id.starts_with("sha256:"))
    );
    assert_eq!(methods["omittedCriterionCount"], 0);
    assert_eq!(methods["criteria"][0]["criterionId"], "AC-01");
    assert_eq!(
        methods["criteria"][0]["selectedMethod"],
        serde_json::Value::Null
    );
    let options = methods["criteria"][0]["options"]
        .as_array()
        .expect("task options");
    assert_eq!(options.len(), 1);
    assert_eq!(options[0]["methodId"], "task-inspection");
    assert_eq!(options[0]["methodKind"], "manual");
    assert!(
        options[0]["methodDigest"]
            .as_str()
            .is_some_and(|id| id.starts_with("sha256:"))
    );
}
