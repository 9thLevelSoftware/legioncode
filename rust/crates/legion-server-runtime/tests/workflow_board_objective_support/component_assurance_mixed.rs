use super::{Context, TestResult, json, write_preparation};
use legion_contracts::{
    ids::WorkflowCardId,
    workflow_board::{
        WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardUpdatePlanInput as PlanInput,
        WorkflowBoardUpdatePlanResult as Saved, WorkflowCardDetail as Card,
    },
};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_adoption_method_completion as completion,
    decision_delegation::DecisionPrincipal,
};
use legion_server_runtime::ProjectWorkflowBoardService as Board;
pub(super) async fn prove() -> TestResult {
    let (_temp, _orch, board, root) = super::super::setup_m2_board()?;
    super::source(std::path::Path::new(&root))?;
    source(std::path::Path::new(&root))?;
    let preview = board.preview_cli_import(&super::super::preview_input()?)?;
    let compatibility = preview.adoption_compatibility.ok_or("compatibility")?;
    assert_eq!(
        serde_json::to_value(compatibility.verdict)?,
        json!("needsNativeInput")
    );
    assert!(compatibility.required_native_inputs.contains(
        &legion_contracts::workflow_board::WorkflowBoardCliRequiredNativeInput::ComponentAssurance
    ));
    assert!(compatibility.required_native_inputs.contains(
        &legion_contracts::workflow_board::WorkflowBoardCliRequiredNativeInput::MixedMethods
    ));
    assert_eq!(
        compatibility
            .mixed_catalog_draft
            .as_ref()
            .ok_or("mixed draft")?
            .criteria[0]
            .methods
            .iter()
            .map(|method| method.id.as_str())
            .collect::<Vec<_>>(),
        ["check", "price-method"]
    );
    Box::pin(super::prove_case(
        false,
        false,
        false,
        super::MethodCase::TaskAlternative,
    ))
    .await
}
pub(super) fn source(root: &std::path::Path) -> TestResult {
    let mut preparation = super::plan_mapping::source_document(root)?;
    preparation["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methodSelection":"explicit_method","methods":[
        {"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"Input identity is preserved."},
        {"id":"price-method","kind":"assurance","validatorId":"native-price","expectedObservation":"The supplied product JSON has a positive price."}]}]);
    write_preparation(root, &preparation)?;
    Ok(())
}
pub(super) fn author(input: &mut PlanInput) -> TestResult {
    let method = serde_json::from_value(
        json!({"id":"check","kind":"taskCheck","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"automated","checkIds":["check"],"acceptanceProcedure":{"id":"check","procedure":"Run the selected task command and inspect the input identity.","expectedObservation":{"kind":"checkObservation","text":"Input identity is preserved."},"phase":"preDelivery","boundary":"real","fixtures":[]}}}),
    )?;
    input.acceptance_method_catalog.as_mut().ok_or("catalog")?[0]
        .methods
        .insert(0, method);
    let mapping = input.acceptance_method_catalog.as_mut().ok_or("catalog")?[0].methods[0]
        .mapping
        .as_mut()
        .ok_or("mapping")?;
    mapping.procedure = Some(
        mapping
            .acceptance_procedure
            .as_ref()
            .ok_or("procedure")?
            .procedure
            .clone(),
    );
    let check = &mut input.checks.as_mut().ok_or("checks")?[0];
    check.id = "check".into();
    check.criterion_id = Some("AC-01".into());
    check.description = Some("Input identity is preserved.".into());
    Ok(())
}
pub(super) async fn complete(
    board: &Board,
    card: &WorkflowCardId,
    saved: &Saved,
    draft: &Draft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let plan = saved.card.plan.as_ref().ok_or("Plan")?;
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    let review = current
        .cli_adoption_review
        .as_ref()
        .and_then(|review| review.method_completion.as_ref())
        .ok_or("method completion review")?;
    assert_eq!(
        review.status,
        legion_contracts::workflow_board::WorkflowBoardCliMethodCompletionStatus::Confirmable,
        "{:?}",
        review.blocker
    );
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    repo::cli_adoption_assurance_method::validate_source_catalog(draft, manifest, plan)?;
    assert!(review.blocker.is_none(), "{:?}", review.blocker);
    assert_source_refusals(draft, plan)?;
    let input = completion::CompleteMethodsInput {
        receipt_id: "mixed-assurance-completion".into(),
        card_id: card.to_string(),
        expected_revision: i64::try_from(saved.revision)?,
        expected_plan_digest: saved.plan_digest.clone().ok_or("digest")?,
        expected_manifest_digest: manifest.digest.clone(),
        expected_catalog_digest: repo::method_catalog::digest(
            plan.acceptance_method_catalog.as_ref().ok_or("catalog")?,
        )?,
        expected_historical_digest: draft
            .historical_method_choices
            .as_ref()
            .ok_or("history")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        local_methods: vec![completion::LocalMethodFacts {
            criterion_id: "AC-01".into(),
            method_id: "check".into(),
            phase: legion_contracts::workflow_board::WorkflowBoardAcceptancePhase::PreDelivery,
            boundary: legion_contracts::workflow_board::WorkflowBoardAcceptanceBoundary::Real,
            fixtures: vec![],
            route: completion::NativeMethodRoute::TaskCommand,
            external_source: None,
        }],
    };
    let receipt = board.complete_cli_method_catalog(&input, actor).await?;
    assert_eq!(receipt.source_bindings.len(), 2);
    if let Some(path) = std::env::var_os("LEGIONCODE_TEST_MIXED_ASSURANCE_WIRE") {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        serde_json::to_writer_pretty(
            file,
            &json!({"mixedDraft":completion::mixed_source_draft(draft, manifest)?,"boundCatalog":plan.acceptance_method_catalog}),
        )?;
    }
    Ok(())
}
pub(super) async fn check_alternative(
    board: &Board,
    card: &Card,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
) -> Result<Card, Box<dyn std::error::Error>> {
    let identity = card
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("identity")?;
    let method = identity
        .methods
        .iter()
        .find(|method| method.method_id == "check")
        .ok_or("method")?;
    let chosen = board
        .select_acceptance_method_authenticated(
            &legion_contracts::workflow_board::SelectAcceptanceMethodInput {
                command_id: "choose-mixed-check".into(),
                card_id: card.summary.card_id.clone(),
                expected_revision: card.summary.revision,
                expected_plan_approval_id: card
                    .plan_approval
                    .as_ref()
                    .ok_or("approval")?
                    .id
                    .to_string(),
                catalog_digest: identity.catalog_digest.clone(),
                criterion_id: "AC-01".into(),
                method_id: "check".into(),
                method_digest: method.method_digest.clone(),
            },
            actor.subject,
            actor.session,
        )
        .await?;
    let run = board.start_stage(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":chosen.card.summary.revision,"stage":"execute","taskId":"task","modelSelection":super::super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    let checked = board
        .run_planned_check(card.summary.card_id.as_str(), "check", Some(run.revision))
        .await?;
    assert!(
        checked
            .check_receipts
            .iter()
            .any(|receipt| receipt.check_id == "check"
                && receipt.status
                    == legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed)
    );
    let worker = context.orchestrator.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(context.orchestrator.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "mixed-assurance".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card.summary.card_id}),
    )?)?;
    let view = serde_json::to_value(&current)?;
    board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":current.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Inspected the exact native input after its current task Check.","expectedProcedureDigest":view["acObservations"][0]["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":view["shipReadiness"]["productSnapshotDigest"]}))?, actor.subject, actor.session).await?;
    assert_unselected(context, &card.summary.card_id)?;
    Ok(board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card.summary.card_id}),
    )?)?)
}
fn assert_unselected(context: Context<'_>, card: &WorkflowCardId) -> TestResult {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let row = repo::get_card_detail(&conn, card.as_str())?.card;
    assert!(
        repo::component_assurance_evidence::require_current_pass(&conn, &row)?.is_empty(),
        "Unselected Assurance must not become an all-of obligation"
    );
    assert!(
        repo::cli_component_assurance::latest_receipt(
            &conn,
            card.as_str(),
            &repo::cli_component_assurance::current_binding(&conn, card.as_str())?
                .ok_or("binding")?
                .binding_digest
        )?
        .is_none()
    );
    assert!(
        !repo::ship_blockers::compute_ship_blockers(&conn, card.as_str())?
            .iter()
            .any(|blocker| blocker.id == "blocker-ac-AC-01")
    );
    Ok(())
}
pub(super) fn retain_client_seed(
    home: &std::path::Path,
    root: &std::path::Path,
    catalog: &std::path::Path,
    card: &Card,
) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(path) = std::env::var_os("LEGION_REALIGNMENT_MIXED_ASSURANCE_CLIENT_SEED") else {
        return Ok(false);
    };
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer_pretty(
        file,
        &json!({"home":home,"workspace":root,"catalog":catalog,
        "projectId":card.summary.project_id,"cardId":card.summary.card_id,"cardRevision":card.summary.revision,
        "stage":"plan","specDigest":card.spec.spec_digest,"specApprovalId":card.spec_approval.as_ref().map(|approval|&approval.id)}),
    )?;
    Ok(true)
}

fn assert_source_refusals(
    draft: &Draft,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> TestResult {
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    for mutation in [
        "order",
        "predicate",
        "owner",
        "omitted",
        "extra",
        "divergent-mirror",
    ] {
        let mut changed = plan.clone();
        match mutation {
            "order" => changed
                .acceptance_method_catalog
                .as_mut()
                .ok_or("catalog")?[0]
                .methods
                .reverse(),
            "owner" => changed.checks[0].owner_task_id = None,
            "divergent-mirror" => {
                changed
                    .acceptance_method_catalog
                    .as_mut()
                    .ok_or("catalog")?[0]
                    .methods[0]
                    .mapping
                    .as_mut()
                    .ok_or("mapping")?
                    .procedure = Some("Different observation procedure".into());
            }
            "omitted" => {
                changed
                    .acceptance_method_catalog
                    .as_mut()
                    .ok_or("catalog")?[0]
                    .methods
                    .remove(0);
            }
            "extra" => {
                let methods = &mut changed
                    .acceptance_method_catalog
                    .as_mut()
                    .ok_or("catalog")?[0]
                    .methods;
                methods.push(methods[0].clone());
            }
            _ => {
                changed
                    .acceptance_method_catalog
                    .as_mut()
                    .ok_or("catalog")?[0]
                    .methods[1]
                    .assurance
                    .as_mut()
                    .ok_or("Assurance")?
                    .expected_observation = "substitute".into();
            }
        }
        assert!(
            repo::cli_adoption_assurance_method::validate_source_catalog(draft, manifest, &changed)
                .is_err(),
            "{mutation}"
        );
    }
    Ok(())
}
