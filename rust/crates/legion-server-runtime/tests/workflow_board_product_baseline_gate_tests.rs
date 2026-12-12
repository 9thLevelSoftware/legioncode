#![forbid(unsafe_code)]

#[path = "workflow_board_product_baseline_gate_tests/linked_plan_approval_cannot_cases.rs"]
mod linked_plan_approval_cannot_cases;
#[path = "workflow_board_product_baseline_gate_tests/new_unlinked_greenfield_requires_cases.rs"]
mod new_unlinked_greenfield_requires_cases;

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
