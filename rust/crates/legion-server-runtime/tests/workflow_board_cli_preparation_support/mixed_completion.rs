use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    AcceptanceMethodCatalogEntry, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardCliAdoptionDraft as Draft,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_method_completion as completion, cli_adoption_plan_mapping as mapping,
    cli_adoption_spec_mapping as spec_mapping, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path, sync::Arc};
fn source(root: &Path) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methodSelection":"explicit_method","methods":[{"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"Input identity is preserved."},{"id":"integrated","kind":"integration_check","command":"git status --porcelain","expectedObservation":"exit code 0"},{"id":"manual-review","kind":"manual","procedure":"Inspect the exact approved input visually.","expectedObservation":"Visual input matches."},{"id":"external-review","kind":"external","procedure":"Read the independent current review.","expectedObservation":"Current review confirms input."}]}]);
    write_preparation(root, &source)?;
    fs::write(
        root.join(".legion-cli/workflow/plan-approval.yaml"),
        serde_json::to_vec(
            &json!({"specId":"spec-integrity","verificationCommands":["git status --porcelain"]}),
        )?,
    )?;

    fs::write(
        root.join(".legion-cli/workflow/acceptance.yaml"),
        serde_json::to_vec(
            &json!({"schemaVersion":"legion-cli-acceptance-receipt/v1","specId":"spec-integrity","planFingerprint":"a".repeat(64),"approvalId":"historical-only","productFingerprint":"b".repeat(64),"recordedAt":"2026-11-28T00:00:00Z","recordedBy":"historical-reviewer","entries":[{"id":"AC-01","status":"passed","methodId":"external-review","evidenceRef":"historical://review","evidenceDigest":"c".repeat(64)}]}),
        )?,
    )?;
    Ok(())
}
fn catalog() -> Result<Vec<AcceptanceMethodCatalogEntry>, serde_json::Error> {
    serde_json::from_value(json!([{"criterionId":"AC-01","methods":[
        {"id":"check","kind":"taskCheck","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"automated","checkIds":["check"],"acceptanceProcedure":{"id":"check","procedure":"Run the selected task command, then inspect the approved input bytes.","expectedObservation":{"kind":"checkObservation","text":"Input identity is preserved."},"phase":"preDelivery","boundary":"real","fixtures":[]}}},
        {"id":"integrated","kind":"integrationCheck","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"automated","checkIds":["integrated"],"acceptanceProcedure":{"id":"integrated","procedure":"Run the integrated command after all responsible native tasks settle.","expectedObservation":{"kind":"exitCode","exitCode":0},"phase":"preDelivery","boundary":"real","fixtures":[]}}},
        {"id":"manual-review","kind":"manual","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"manual","acceptanceProcedure":{"id":"manual-review","procedure":"Inspect the exact approved input visually.","expectedObservation":{"kind":"observation","text":"Visual input matches."},"phase":"preDelivery","boundary":"real","fixtures":[]}}},
        {"id":"external-review","kind":"external","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"external","externalSource":"current-review","acceptanceProcedure":{"id":"external-review","procedure":"Read the independent current review.","expectedObservation":{"kind":"observation","text":"Current review confirms input."},"phase":"preDelivery","boundary":"real","fixtures":[]}}}
    ]}]))
}
#[tokio::test]
async fn mixed_source_methods_require_fresh_one_of_selection_and_native_check_observation()
-> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let compatibility = assert_public_mixed_preview(&preview)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("mixed-owner"),
        )?
    };
    let adopted=board.adopt_assessed_cli_draft_authenticated(&legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput{draft:WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},expected_compatibility_digest:compatibility},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|source| source.adoption.as_ref())
        .ok_or("draft")?;
    let shape =
        completion::mixed_source_draft(draft, draft.plan_obligations.as_ref().ok_or("manifest")?)?;
    assert_eq!(
        shape.criteria[0]
            .methods
            .iter()
            .map(|method| method.id.as_str())
            .collect::<Vec<_>>(),
        ["check", "integrated", "manual-review", "external-review"]
    );
    assert_eq!(shape.criteria[0].methods[0].procedure, None);
    assert_eq!(
        shape.criteria[0].methods[0].task_id.as_deref(),
        Some("task")
    );
    assert_eq!(shape.criteria[0].methods[2].source_command, None);
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "mixed-spec".into(),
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
    assert_saved_mixed_projection(&board, &adopted.card_id, &preview)?;
    Box::pin(author_and_confirm(
        &board,
        &orch,
        adopted.card_id.as_str(),
        approved.revision,
        draft,
        actor,
    ))
    .await
}
fn input(
    card: &str,
    updated: &legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    draft: &Draft,
) -> Result<completion::CompleteMethodsInput, Box<dyn std::error::Error>> {
    use completion::{LocalMethodFacts, NativeMethodRoute};
    let methods = [
        ("check", NativeMethodRoute::TaskCommand, None),
        ("integrated", NativeMethodRoute::IntegrationCommand, None),
        (
            "manual-review",
            NativeMethodRoute::ManualHumanObservation,
            None,
        ),
        (
            "external-review",
            NativeMethodRoute::ExternalHumanObservation,
            Some("current-review"),
        ),
    ]
    .map(|(id, route, external)| LocalMethodFacts {
        criterion_id: "AC-01".into(),
        method_id: id.into(),
        phase: legion_contracts::workflow_board::WorkflowBoardAcceptancePhase::PreDelivery,
        boundary: legion_contracts::workflow_board::WorkflowBoardAcceptanceBoundary::Real,
        fixtures: vec![],
        route,
        external_source: external.map(str::to_owned),
    })
    .to_vec();
    Ok(completion::CompleteMethodsInput {
        receipt_id: "mixed-completion".into(),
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
            &catalog()?,
        )?,
        expected_historical_digest: draft
            .historical_method_choices
            .as_ref()
            .ok_or("history")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        local_methods: methods,
    })
}
async fn author_and_confirm(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &Arc<legion_orchestrator::Orchestrator>,
    card: &str,
    revision: u64,
    draft: &Draft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let mut plan = plan_mapping::plan(card, revision)?;
    plan.ac_mappings = Some(vec![]);
    plan.acceptance_method_catalog = Some(catalog()?);
    plan.checks.as_mut().ok_or("checks")?[0].description =
        Some("Input identity is preserved.".into());
    plan.checks.as_mut().ok_or("checks")?.push(serde_json::from_value(json!({"id":"integrated","criterionId":"AC-01","argv":["git","status","--porcelain"],"description":"exit code 0"}))?);
    let updated = Box::pin(board.update_plan(&plan)).await?;
    assert_source_refusals(draft, updated.card.plan.as_ref().ok_or("Plan")?)?;
    let complete = input(card, &updated, draft)?;
    let confirm = mapping::ConfirmPlanMappingInput {
        receipt_id: "mixed-plan".into(),
        card_id: card.into(),
        expected_revision: complete.expected_revision,
        expected_plan_digest: complete.expected_plan_digest.clone(),
        expected_manifest_digest: complete.expected_manifest_digest.clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "mixed-spec".into(),
    };
    assert!(
        board
            .confirm_cli_plan_mapping(&confirm, actor)
            .await
            .is_err()
    );
    let mut wrong = complete.clone();
    wrong.local_methods[0].route = completion::NativeMethodRoute::ManualHumanObservation;
    assert!(
        board
            .complete_cli_method_catalog(&wrong, actor)
            .await
            .is_err()
    );
    let receipt = board.complete_cli_method_catalog(&complete, actor).await?;
    assert_eq!(receipt.source_bindings.len(), 4);
    assert_eq!(
        receipt.source_bindings[1]["integrationSource"]["path"],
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
    Box::pin(select_check_and_observe(board, orch, &approved.card, actor)).await
}
async fn select_check_and_observe(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    use legion_persistence::workflow_board_repo::method_catalog as methods;
    let id = card
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("identity")?;
    let method = id
        .methods
        .iter()
        .find(|method| method.method_id == "check")
        .ok_or("method")?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert!(methods::selected(&conn, card.summary.card_id.as_str(), "AC-01")?.is_none());
    }
    let selected = board
        .select_acceptance_method_authenticated(
            &legion_contracts::workflow_board::SelectAcceptanceMethodInput {
                command_id: "mixed-fresh-selection".into(),
                card_id: card.summary.card_id.clone(),
                expected_revision: card.summary.revision,
                expected_plan_approval_id: card
                    .plan_approval
                    .as_ref()
                    .ok_or("approval")?
                    .id
                    .to_string(),
                catalog_digest: id.catalog_digest.clone(),
                criterion_id: "AC-01".into(),
                method_id: "check".into(),
                method_digest: method.method_digest.clone(),
            },
            actor.subject,
            actor.session,
        )
        .await?;
    assert!(claim(board, &selected.card, actor).await.is_err());
    let run=board.start_stage(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":selected.card.summary.revision,"stage":"execute","taskId":"task","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    let checked = board
        .run_planned_check(card.summary.card_id.as_str(), "check", Some(run.revision))
        .await?;
    let receipt = checked
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "check")
        .ok_or("receipt")?;
    assert_eq!(
        receipt.status,
        legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed
    );
    assert_eq!(receipt.owner_task_id.as_deref(), Some("task"));
    assert_eq!(receipt.criterion_id.as_deref(), Some("AC-01"));
    let worker = orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "mixed-task".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":card.summary.card_id}),
    )?)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let status:String=conn.query_row("SELECT status FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01'",[card.summary.card_id.as_str()],|row|row.get(0))?;
        assert_eq!(
            status, "pending",
            "A successful command cannot prove narrative source observation"
        );
    }
    claim(board, &current, actor).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        mapping::require_approved(&conn, card.summary.card_id.as_str())?;
        let rows: Vec<(String, String)> = conn
            .prepare("SELECT method,status FROM workflow_board_ac_evidence WHERE card_id=?1")?
            .query_map([card.summary.card_id.as_str()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        assert_eq!(rows, [("automated".into(), "pass".into())]);
    }
    Box::pin(select_integrated_latest(
        board,
        orch,
        &card.summary.card_id,
        actor,
    ))
    .await?;
    Ok(())
}
async fn claim(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let view = serde_json::to_value(card)?;
    board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Inspected the approved input after its exact current native task Check.","expectedProcedureDigest":view["acObservations"][0]["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":view["shipReadiness"]["productSnapshotDigest"]}))?,actor.subject,actor.session).await?;
    Ok(())
}
fn assert_source_refusals(
    draft: &Draft,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> TestResult {
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    completion::validate_source_catalog(draft, manifest, plan)?;
    for change in [
        "order",
        "kind",
        "owner",
        "command",
        "predicate",
        "human-procedure",
        "history-evidence",
        "integrated-owner",
    ] {
        let mut changed = plan.clone();
        let methods = &mut changed
            .acceptance_method_catalog
            .as_mut()
            .ok_or("catalog")?[0]
            .methods;
        match change {
            "order" => methods.reverse(),
            "kind" => {
                methods[0].kind =
                    legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck;
            }
            "owner" => changed.checks[0].owner_task_id = None,
            "command" => changed.checks[0].argv = vec!["git".into(), "status".into()],
            "predicate" => {
                methods[0]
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
            "human-procedure" => {
                methods[2]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .acceptance_procedure
                    .as_mut()
                    .ok_or("procedure")?
                    .procedure = "Generic manual fallback".into();
            }
            "integrated-owner" => {
                changed
                    .checks
                    .iter_mut()
                    .find(|check| check.id == "integrated")
                    .ok_or("integrated Check")?
                    .owner_task_id = Some("task".into());
            }
            "history-evidence" => {
                methods[3]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .external_ref = Some("historical://review".into());
            }
            _ => return Err("fixture".into()),
        }
        assert!(
            completion::validate_source_catalog(draft, manifest, &changed).is_err(),
            "{change}"
        );
    }
    assert_source_obligation_refusals(draft)
}

fn assert_source_obligation_refusals(draft: &Draft) -> TestResult {
    let mut substitute = draft.clone();
    let manifest = substitute.plan_obligations.as_mut().ok_or("manifest")?;
    let mapping = manifest
        .obligations
        .iter_mut()
        .find(|row| row.key.starts_with("acceptanceMappings/"))
        .and_then(|row| row.payload.as_mut())
        .ok_or("mapping")?;
    mapping["methods"][1]["command"] = json!("git diff --exit-code");
    let integrated = manifest
        .obligations
        .iter_mut()
        .find(|row| row.key == "integrationSource/planApproval")
        .and_then(|row| row.payload.as_mut())
        .ok_or("integration source")?;
    integrated["document"]["verificationCommands"] = json!(["git diff --exit-code"]);
    let refusal = completion::mixed_source_draft(
        &substitute,
        substitute.plan_obligations.as_ref().ok_or("manifest")?,
    )
    .expect_err("Source Plan membership cannot turn a task command into integrated evidence");
    assert!(refusal.to_string().contains("distinct integrated boundary"));
    let mut missing = draft.clone();
    missing
        .plan_obligations
        .as_mut()
        .ok_or("manifest")?
        .obligations
        .retain(|row| row.key != "integrationSource/planApproval");
    assert!(
        completion::mixed_source_draft(
            &missing,
            missing.plan_obligations.as_ref().ok_or("manifest")?
        )
        .is_err()
    );
    let mut duplicate = draft.clone();
    let raw = duplicate
        .plan_obligations
        .as_mut()
        .ok_or("manifest")?
        .obligations
        .iter_mut()
        .find(|row| row.key.starts_with("acceptanceMappings/"))
        .and_then(|row| row.payload.as_mut())
        .ok_or("source")?;
    let mut option = raw["methods"][0].clone();
    option["id"] = json!("same-command-option");
    raw["methods"].as_array_mut().ok_or("methods")?.push(option);
    let refusal = completion::mixed_source_draft(
        &duplicate,
        duplicate.plan_obligations.as_ref().ok_or("manifest")?,
    )
    .expect_err("Ambiguous repeated task command cannot promise a native catalog");
    assert!(refusal.to_string().contains("unambiguous task commands"));
    let mut unknown = draft.clone();
    let manifest = unknown.plan_obligations.as_mut().ok_or("manifest")?;
    let raw = manifest
        .obligations
        .iter_mut()
        .find(|row| row.key.starts_with("acceptanceMappings/"))
        .and_then(|row| row.payload.as_mut())
        .ok_or("source")?;
    raw["methods"][2]["kind"] = json!("assurance");
    raw["methods"][2]["validatorId"] = json!("unknown-validator");
    assert!(
        completion::mixed_source_draft(
            &unknown,
            unknown.plan_obligations.as_ref().ok_or("manifest")?
        )
        .is_err()
    );
    Ok(())
}

fn assert_public_mixed_preview(
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
) -> Result<String, Box<dyn std::error::Error>> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
        WorkflowBoardCliMixedNativeField as Field, WorkflowBoardCliRequiredNativeInput as Required,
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
    assert_eq!(assessment.required_native_inputs, [Required::MixedMethods]);
    let source = assessment
        .mixed_catalog_draft
        .as_ref()
        .ok_or("mixed source catalog")?;
    assert_eq!(source.criteria[0].task_ids, ["task"]);
    let task = &source.criteria[0].methods[0];
    assert_eq!(task.source_command.as_deref(), Some("git diff --exit-code"));
    assert_eq!(
        task.argv,
        Some(vec!["git".into(), "diff".into(), "--exit-code".into()])
    );
    assert_eq!(
        task.expected_observation,
        legion_contracts::workflow_board::WorkflowBoardExpectedObservation::CheckObservation {
            text: "Input identity is preserved.".into()
        }
    );
    assert_eq!(
        task.required_local_fields,
        [
            Field::Procedure,
            Field::Phase,
            Field::Boundary,
            Field::Fixtures,
            Field::Route
        ]
    );
    let integrated = &source.criteria[0].methods[1];
    assert_eq!(
        integrated.kind,
        legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck
    );
    assert_eq!(integrated.task_id, None);
    assert_eq!(
        integrated.source_command.as_deref(),
        Some("git status --porcelain")
    );
    assert_eq!(integrated.procedure, None);
    assert_eq!(
        source
            .integration_source
            .as_ref()
            .ok_or("original integrated Plan")?
            .path,
        ".legion-cli/workflow/plan-approval.yaml"
    );
    let wire = serde_json::to_value(source)?;
    assert!(wire.pointer("/criteria/0/methods/0/procedure").is_none());
    assert!(wire.pointer("/criteria/0/methods/0/phase").is_none());
    assert!(wire.pointer("/criteria/0/methods/0/boundary").is_none());
    assert!(!preview.can_apply);
    Ok(assessment.compatibility_digest.clone())
}
fn assert_saved_mixed_projection(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
) -> TestResult {
    let review = board
        .get_card_detail(&serde_json::from_value(
            json!({"cardId":card,"projectId":"proj-board-1"}),
        )?)?
        .cli_adoption_review
        .ok_or("saved review")?;
    assert_eq!(
        review.mixed_catalog_draft,
        preview
            .adoption_compatibility
            .as_ref()
            .ok_or("preview")?
            .mixed_catalog_draft
    );
    let plan = review.suggested_plan.ok_or("source-only task Plan")?;
    assert_eq!(plan.ac_mappings, []);
    assert!(
        plan.acceptance_method_catalog
            .as_ref()
            .is_none_or(Vec::is_empty)
    );
    assert_eq!(plan.checks.len(), 1);
    assert_eq!(plan.checks[0].owner_task_id.as_deref(), Some("task"));
    assert_eq!(plan.checks[0].criterion_id, None);
    Ok(())
}

async fn select_integrated_latest(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    use legion_persistence::workflow_board_repo::method_catalog as methods;
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    assert_eq!(
        current.tasks[0].status,
        Some(legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed)
    );
    let identity = current
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("identity")?;
    let option = identity
        .methods
        .iter()
        .find(|method| method.method_id == "integrated")
        .ok_or("integration method")?;
    let selected = board
        .select_acceptance_method_authenticated(
            &legion_contracts::workflow_board::SelectAcceptanceMethodInput {
                command_id: "mixed-latest-integration-choice".into(),
                card_id: card.clone(),
                expected_revision: current.summary.revision,
                expected_plan_approval_id: current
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
        let state:(String,Option<String>,String)=conn.query_row("SELECT status,observed_procedure_digest,check_ids_json FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01'",[card.as_str()],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
        assert_eq!(state, ("pending".into(), None, "[\"integrated\"]".into()));
        assert!(!methods::checks_current(
            &conn,
            card.as_str(),
            "AC-01",
            "[\"integrated\"]"
        )?);
        methods::validate_check_selection(&conn, card.as_str(), "integrated")?;
    }
    let checked = board
        .run_planned_check(
            card.as_str(),
            "integrated",
            Some(selected.card.summary.revision),
        )
        .await?;
    let receipt = checked
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "integrated")
        .ok_or("integration receipt")?;
    assert_eq!(
        receipt.status,
        legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed
    );
    assert_eq!(receipt.argv, ["git", "status", "--porcelain"]);
    assert_eq!(receipt.owner_task_id, None);
    assert_eq!(receipt.criterion_id.as_deref(), Some("AC-01"));
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        methods::selected(&conn, card.as_str(), "AC-01")?
            .ok_or("latest selection")?
            .method_id,
        "integrated"
    );
    assert!(methods::checks_current(
        &conn,
        card.as_str(),
        "AC-01",
        "[\"integrated\"]"
    )?);
    mapping::require_approved(&conn, card.as_str())?;
    Ok(())
}
