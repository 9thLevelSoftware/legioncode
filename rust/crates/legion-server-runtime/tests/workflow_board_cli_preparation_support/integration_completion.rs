use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput;
use serde_json::json;
use std::{fs, path::Path};
#[tokio::test]
async fn integration_options_capture_exact_source_plan_without_adopting_its_authority() -> TestResult
{
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = plan_mapping::source_document(root)?;
    source["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methodSelection":"explicit_method","methods":[{"id":"integrated","kind":"integration_check","command":"git status --porcelain","expectedObservation":"exit code 0"},{"id":"alternative","kind":"integration_check","command":"git status --short","expectedObservation":"Components preserve output."}]}]);
    write_preparation(root, &source)?;
    let historical = json!({"schemaVersion":"legion-cli-plan-approval/v1","specId":"spec-integrity","approvalId":"historical-only","verificationCommands":["git status --porcelain","git status --short"]});
    let path = root.join(".legion-cli/workflow/plan-approval.yaml");
    fs::write(&path, serde_json::to_vec(&historical)?)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    assert!(!preview.can_apply);
    let captured = preview
        .source_input_manifest
        .as_ref()
        .ok_or("source inventory")?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("integration-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|p| p.adoption.as_ref())
        .ok_or("draft")?;
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    let row = manifest
        .obligations
        .iter()
        .find(|row| row.key == "integrationSource/planApproval")
        .ok_or("integration source")?;
    assert_eq!(
        row.payload.as_ref().ok_or("payload")?["document"],
        historical
    );
    let projected =
        legion_persistence::workflow_board_repo::cli_adoption_integration_source::assess_source(
            manifest,
            ".legion-cli/workflow/plan-approval.yaml",
            &captured.files,
        )?;
    assert_eq!(projected.criteria[0].methods[0].id, "integrated");
    assert_eq!(projected.criteria[0].methods[1].id, "alternative");
    assert_eq!(projected.criteria[0].task_ids, ["task"]);
    let draft_shape=legion_persistence::workflow_board_repo::cli_adoption_method_completion::integration_source_draft(draft,manifest,".legion-cli/workflow/plan-approval.yaml",&captured.files)?;
    assert_eq!(
        draft_shape.criteria[0].methods[1].expected_observation,
        legion_contracts::workflow_board::WorkflowBoardExpectedObservation::CheckObservation {
            text: "Components preserve output.".into()
        }
    );
    let source_only = serde_json::to_value(draft_shape)?;
    assert!(source_only.pointer("/criteria/0/methods/0/phase").is_none());
    assert!(
        source_only
            .pointer("/criteria/0/methods/0/procedure")
            .is_none()
    );

    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let current: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_approvals WHERE card_id=?1 AND status='valid'",
        [adopted.card_id.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(current, 0);
    let import = legion_persistence::workflow_board_repo::get_cli_import_by_card(
        &conn,
        adopted.card_id.as_str(),
    )?
    .ok_or("import")?;
    let saved: serde_json::Value = serde_json::from_str(&import.import_provenance_json)?;
    assert_eq!(
        saved["adoption"]["planObligations"],
        serde_json::to_value(manifest)?
    );
    Ok(())
}
fn write_integration_source(root: &Path) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methodSelection":"explicit_method","methods":[{"id":"integrated","kind":"integration_check","command":"git status --porcelain","expectedObservation":"exit code 0"},{"id":"alternative","kind":"integration_check","command":"git status --short","expectedObservation":"Components preserve output."}]}]);
    write_preparation(root, &source)?;
    fs::write(
        root.join(".legion-cli/workflow/plan-approval.yaml"),
        serde_json::to_vec(
            &json!({"specId":"spec-integrity","verificationCommands":["git status --porcelain","git status --short"]}),
        )?,
    )?;
    fs::write(
        root.join(".legion-cli/workflow/acceptance.yaml"),
        serde_json::to_vec(
            &json!({"schemaVersion":"legion-cli-acceptance-receipt/v1","specId":"spec-integrity","planFingerprint":"a".repeat(64),"approvalId":"historical-only","productFingerprint":"b".repeat(64),"recordedAt":"2026-11-28T00:00:00Z","recordedBy":"historical-reviewer","entries":[{"id":"AC-01","status":"passed","methodId":"alternative","note":"Historical integration choice","evidenceRef":"historical://integration","evidenceDigest":"c".repeat(64)}]}),
        )?,
    )?;
    Ok(())
}
fn integration_catalog()
-> Result<Vec<legion_contracts::workflow_board::AcceptanceMethodCatalogEntry>, serde_json::Error> {
    serde_json::from_value(json!([{"criterionId":"AC-01","methods":[
        {"id":"integrated","kind":"integrationCheck","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"automated","checkIds":["integrated"],"acceptanceProcedure":{"id":"integrated","procedure":"Run the integrated repository Check after responsible tasks settle.","expectedObservation":{"kind":"exitCode","exitCode":0},"phase":"preDelivery","boundary":"real","fixtures":[]}}},
        {"id":"alternative","kind":"integrationCheck","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"automated","checkIds":["alternative"],"acceptanceProcedure":{"id":"alternative","procedure":"Run the integrated repository Check and observe component behavior.","expectedObservation":{"kind":"checkObservation","text":"Components preserve output."},"phase":"preDelivery","boundary":"real","fixtures":[]}}}
    ]}]))
}
#[tokio::test]
async fn explicit_integration_completion_binds_source_scope_and_fresh_one_of_selection()
-> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_spec_mapping as spec_map, decision_delegation::DecisionPrincipal,
    };
    let (_temp, orch, board, root) = setup_m2_board()?;
    write_integration_source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let compatibility = assert_public_integration_preview(&preview)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("integration-owner"),
        )?
    };
    let adopted=board.adopt_assessed_cli_draft_authenticated(&legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput{draft:WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},expected_compatibility_digest:compatibility},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|p| p.adoption.as_ref())
        .ok_or("draft")?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = spec_map::ConfirmSpecMappingInput {
        receipt_id: "integration-spec".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,actor.subject,actor.session).await?;
    let saved = board
        .get_card_detail(&serde_json::from_value(
            json!({"cardId":adopted.card_id,"projectId":"proj-board-1"}),
        )?)?
        .cli_adoption_review
        .ok_or("saved review")?;
    assert_eq!(
        saved.integration_catalog_draft,
        preview
            .adoption_compatibility
            .as_ref()
            .ok_or("preview")?
            .integration_catalog_draft
    );
    let suggested = saved
        .suggested_plan
        .ok_or("integration source-only suggestion")?;
    assert_eq!(suggested.ac_mappings, []);
    assert!(
        suggested
            .acceptance_method_catalog
            .as_ref()
            .is_none_or(Vec::is_empty)
    );
    assert_eq!(suggested.checks.len(), 1);
    assert_eq!(suggested.checks[0].owner_task_id.as_deref(), Some("task"));
    assert_eq!(suggested.checks[0].criterion_id, None);
    Box::pin(complete_integration_lifecycle(
        &board,
        &orch,
        adopted.card_id.as_str(),
        approved.revision,
        draft,
        actor,
    ))
    .await
}
async fn complete_integration_lifecycle(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &str,
    revision: u64,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_method_completion as completion, cli_adoption_plan_mapping as mapping,
    };
    let mut plan = plan_mapping::plan(card, revision)?;
    for check in plan.checks.as_mut().ok_or("checks")? {
        check.criterion_id = None;
    }
    plan.checks.as_mut().ok_or("checks")?.extend(serde_json::from_value::<Vec<legion_contracts::workflow_board::WorkflowBoardPlannedCheck>>(json!([{"id":"integrated","criterionId":"AC-01","argv":["git","status","--porcelain"],"description":"exit code 0"},{"id":"alternative","criterionId":"AC-01","argv":["git","status","--short"],"description":"Components preserve output."}]))?);
    plan.ac_mappings = Some(vec![]);
    plan.acceptance_method_catalog = Some(integration_catalog()?);
    let updated = Box::pin(board.update_plan(&plan)).await?;
    let updated = Box::pin(partial_check_update(
        board,
        orch,
        card,
        updated.revision,
        plan.checks.as_deref().ok_or("checks")?,
    ))
    .await?;
    assert_integration_catalog_refusals(draft, updated.card.plan.as_ref().ok_or("Plan")?)?;
    let input = integration_completion_input(card, &updated, draft)?;
    let confirm = mapping::ConfirmPlanMappingInput {
        receipt_id: "integration-plan".into(),
        card_id: card.into(),
        expected_revision: input.expected_revision,
        expected_plan_digest: input.expected_plan_digest.clone(),
        expected_manifest_digest: input.expected_manifest_digest.clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "integration-spec".into(),
    };
    assert!(
        board
            .confirm_cli_plan_mapping(&confirm, actor)
            .await
            .is_err()
    );
    let mut wrong = input.clone();
    wrong.local_methods[0].route = completion::NativeMethodRoute::ManualHumanObservation;
    assert!(
        board
            .complete_cli_method_catalog(&wrong, actor)
            .await
            .is_err()
    );
    let receipt = board.complete_cli_method_catalog(&input, actor).await?;
    let historical =
        serde_json::to_value(draft.historical_method_choices.as_ref().ok_or("history")?)?;
    assert_eq!(
        historical.pointer("/receipt/entries/0/methodId"),
        Some(&json!("alternative"))
    );

    assert_eq!(
        receipt.source_bindings[0]["integrationSource"]["path"],
        ".legion-cli/workflow/plan-approval.yaml"
    );
    board.confirm_cli_plan_mapping(&confirm, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Box::pin(select_integrated_and_assert_boundary(
        board,
        orch,
        &approved.card,
        actor,
    ))
    .await
}
async fn select_integrated_and_assert_boundary(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_plan_mapping as mapping, method_catalog as methods,
    };
    let identity = card
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("identity")?;
    let option = identity
        .methods
        .iter()
        .find(|method| method.method_id == "integrated")
        .ok_or("method")?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert!(methods::selected(&conn, card.summary.card_id.as_str(), "AC-01")?.is_none());
    }
    board
        .select_acceptance_method_authenticated(
            &legion_contracts::workflow_board::SelectAcceptanceMethodInput {
                command_id: "integration-native-choice".into(),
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
                method_id: "integrated".into(),
                method_digest: option.method_digest.clone(),
            },
            actor.subject,
            actor.session,
        )
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        mapping::require_approved(&conn, card.summary.card_id.as_str())?;
        assert!(
            methods::validate_check_selection(&conn, card.summary.card_id.as_str(), "integrated")
                .is_err()
        );
        assert!(!methods::checks_current(
            &conn,
            card.summary.card_id.as_str(),
            "AC-01",
            "[\"integrated\"]"
        )?);
    }
    Box::pin(settle_integration_task(board, orch, &card.summary.card_id)).await?;
    let ready = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":card.summary.card_id}),
    )?)?;
    assert_eq!(
        ready.tasks[0].status,
        Some(legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed)
    );
    let checked = board
        .run_planned_check(
            card.summary.card_id.as_str(),
            "integrated",
            Some(ready.summary.revision),
        )
        .await?;
    let receipt = checked
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "integrated")
        .ok_or("integrated receipt")?;
    assert_eq!(
        receipt.status,
        legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed
    );
    assert_eq!(receipt.argv, ["git", "status", "--porcelain"]);
    assert_eq!(receipt.owner_task_id, None);
    assert_eq!(receipt.exit_code, Some(0));
    assert_eq!(
        receipt.plan_digest,
        card.plan.as_ref().and_then(|plan| plan.plan_digest.clone())
    );
    assert!(receipt.product_snapshot_digest.is_some());
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    methods::validate_check_selection(&conn, card.summary.card_id.as_str(), "integrated")?;
    assert!(methods::checks_current(
        &conn,
        card.summary.card_id.as_str(),
        "AC-01",
        "[\"integrated\"]"
    )?);
    mapping::require_approved(&conn, card.summary.card_id.as_str())?;

    Ok(())
}

fn assert_integration_catalog_refusals(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> TestResult {
    use legion_persistence::workflow_board_repo::cli_adoption_method_completion::validate_source_catalog;
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    validate_source_catalog(draft, manifest, plan)?;
    for change in [
        "order",
        "scope",
        "owner",
        "command",
        "observation",
        "boundary",
    ] {
        let mut changed = plan.clone();
        let methods = &mut changed
            .acceptance_method_catalog
            .as_mut()
            .ok_or("catalog")?[0]
            .methods;
        match change {
            "order" => methods.reverse(),
            "scope" => methods[0].task_ids = vec!["foreign".into()],
            "owner" => {
                changed
                    .checks
                    .iter_mut()
                    .find(|c| c.id == "integrated")
                    .ok_or("check")?
                    .owner_task_id = Some("task".into());
            }
            "command" => {
                changed
                    .checks
                    .iter_mut()
                    .find(|c| c.id == "integrated")
                    .ok_or("check")?
                    .argv = vec!["git".into(), "diff".into(), "--exit-code".into()];
            }
            "observation" => {
                methods[1]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .acceptance_procedure
                    .as_mut()
                    .ok_or("procedure")?
                    .expected_observation =
                    legion_contracts::workflow_board::WorkflowBoardExpectedObservation::ExitCode {
                        exit_code: 0,
                    }
            }
            "boundary" => {
                methods[0]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .acceptance_procedure
                    .as_mut()
                    .ok_or("procedure")?
                    .fixtures = vec!["task-local-fixture".into()];
            }
            _ => return Err("fixture change".into()),
        }
        assert!(
            validate_source_catalog(draft, manifest, &changed).is_err(),
            "{change}"
        );
    }
    assert_distinct_integration_source_ids(draft, plan)
}

fn assert_distinct_integration_source_ids(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> TestResult {
    use legion_persistence::workflow_board_repo::cli_adoption_method_completion::validate_source_catalog;
    let mut duplicate = draft.clone();
    let spec = duplicate.spec_obligations.as_mut().ok_or("Spec")?;
    let mut criterion = spec
        .obligations
        .iter()
        .find(|row| {
            row.kind
                == legion_contracts::workflow_board::WorkflowBoardCliSourceObligationKind::Criterion
        })
        .ok_or("criterion")?
        .clone();
    criterion.key = "acceptance/1:AC-02".into();
    criterion.payload.as_mut().ok_or("payload")?["id"] = json!("AC-02");
    spec.obligations.push(criterion);
    let manifest = duplicate.plan_obligations.as_mut().ok_or("Plan manifest")?;
    let mut source = manifest
        .obligations
        .iter()
        .find(|row| row.key.starts_with("acceptanceMappings/"))
        .ok_or("mapping")?
        .clone();
    source.key = "acceptanceMappings/1".into();
    source.payload.as_mut().ok_or("payload")?["criterionId"] = json!("AC-02");
    manifest.obligations.push(source);
    let refusal = validate_source_catalog(
        &duplicate,
        duplicate.plan_obligations.as_ref().ok_or("manifest")?,
        plan,
    )
    .expect_err("Colliding source options cannot form distinct native integration Check IDs");
    assert!(
        refusal
            .to_string()
            .contains("distinct native Check identities")
    );
    Ok(())
}

fn assert_public_integration_preview(
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
) -> Result<String, Box<dyn std::error::Error>> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
        WorkflowBoardCliRequiredNativeInput as Required,
    };
    let assessment = preview
        .adoption_compatibility
        .as_ref()
        .ok_or("assessment")?;
    assert_eq!(
        assessment.verdict,
        Verdict::NeedsNativeInput,
        "{assessment:?}"
    );
    assert_eq!(
        assessment.required_native_inputs,
        [Required::IntegrationMethods]
    );
    let catalog = assessment
        .integration_catalog_draft
        .as_ref()
        .ok_or("integration source options")?;
    assert_eq!(catalog.criteria[0].methods[0].id, "integrated");
    assert_eq!(
        catalog.criteria[0].methods[0].argv,
        ["git", "status", "--porcelain"]
    );
    assert_eq!(catalog.criteria[0].methods[1].id, "alternative");
    assert_eq!(catalog.criteria[0].task_ids, ["task"]);
    let wire = serde_json::to_value(catalog)?;
    assert!(wire.pointer("/criteria/0/methods/0/procedure").is_none());
    assert!(wire.pointer("/criteria/0/methods/0/phase").is_none());
    assert!(wire.pointer("/criteria/0/methods/0/boundary").is_none());
    assert!(!preview.can_apply);
    Ok(assessment.compatibility_digest.clone())
}

async fn settle_integration_task(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
) -> TestResult {
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let run=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":current.summary.revision,"stage":"execute","taskId":"task","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    board
        .run_planned_check(card.as_str(), "check", Some(run.revision))
        .await?;
    let worker = orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "adopted-integration-task".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    Ok(())
}

async fn partial_check_update(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &str,
    revision: u64,
    checks: &[legion_contracts::workflow_board::WorkflowBoardPlannedCheck],
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    Box<dyn std::error::Error>,
> {
    let partial: legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput =
        serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"checks":checks}))?;
    let updated = Box::pin(board.update_plan(&partial)).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let owner: Option<String>=conn.query_row("SELECT owner_task_id FROM workflow_board_planned_checks WHERE card_id=?1 AND check_id='integrated'",[card],|row|row.get(0))?;
        assert_eq!(owner, None);
    }

    Ok(updated)
}

fn integration_completion_input(
    card: &str,
    updated: &legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> Result<
    legion_persistence::workflow_board_repo::cli_adoption_method_completion::CompleteMethodsInput,
    Box<dyn std::error::Error>,
> {
    use legion_persistence::workflow_board_repo::cli_adoption_method_completion as completion;
    let input = completion::CompleteMethodsInput {
        receipt_id: "integration-completion".into(),
        card_id: card.into(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: updated.plan_digest.clone().ok_or("digest")?,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        expected_catalog_digest: legion_persistence::workflow_board_repo::method_catalog::digest(
            &integration_catalog()?,
        )?,
        expected_historical_digest: draft
            .historical_method_choices
            .as_ref()
            .ok_or("history")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        local_methods: ["integrated", "alternative"]
            .map(|id| completion::LocalMethodFacts {
                criterion_id: "AC-01".into(),
                method_id: id.into(),
                phase: legion_contracts::workflow_board::WorkflowBoardAcceptancePhase::PreDelivery,
                boundary: legion_contracts::workflow_board::WorkflowBoardAcceptanceBoundary::Real,
                fixtures: vec![],
                route: completion::NativeMethodRoute::IntegrationCommand,
                external_source: None,
            })
            .to_vec(),
    };
    Ok(input)
}
