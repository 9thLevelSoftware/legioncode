use super::{
    TestResult, plan_mapping, preview_input, serialize_preparation, setup_m2_board,
    write_preparation,
};
use legion_contracts::workflow_board::{
    AcceptanceMethodCatalogEntry, WorkflowBoardAcceptanceBoundary as Boundary,
    WorkflowBoardAcceptancePhase as Phase, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardCliAdoptionDraft as Draft,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_method_completion as completion, cli_adoption_plan_mapping as plan_map,
    cli_adoption_spec_mapping as spec_map, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};
fn write_source(root: &Path) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"notApplicableWhen":"Feature disabled","methods":[{"id":"manual-review","kind":"manual","procedure":"Inspect the exact approved input.","expectedObservation":"The accepted input matches."},{"id":"external-review","kind":"external","procedure":"Inspect the current external review result.","expectedObservation":"The review confirms the accepted input."}],"methodSelection":"explicit_method"}]);
    let spec = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    fs::write(
        &spec,
        fs::read_to_string(&spec)?.replace(
            "    statement: Preserve input identity",
            "    statement: Preserve input identity\n    notApplicableWhen: Feature disabled",
        ),
    )?;
    write_preparation(root, &source)?;
    let historical = json!({"schemaVersion":"legion-cli-acceptance-receipt/v1","specId":"spec-integrity","planFingerprint":"a".repeat(64),"approvalId":"source-plan","productFingerprint":"b".repeat(64),"recordedAt":"2026-11-28T00:00:00Z","recordedBy":"source-reviewer","entries":[{"id":"AC-01","status":"passed","methodId":"external-review","note":"Historical external review","evidenceRef":"historical://result","evidenceDigest":"c".repeat(64)}]});
    fs::write(
        root.join(".legion-cli/workflow/acceptance.yaml"),
        serialize_preparation(&historical)?,
    )?;
    Ok(())
}
fn catalog() -> Result<Vec<AcceptanceMethodCatalogEntry>, serde_json::Error> {
    serde_json::from_value(json!([{"criterionId":"AC-01","methods":[
      {"id":"manual-review","kind":"manual","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"manual","acceptanceProcedure":{"id":"manual-review","procedure":"Inspect the exact approved input.","expectedObservation":{"kind":"observation","text":"The accepted input matches."},"phase":"preDelivery","boundary":"real","fixtures":["fixture:review"],"applicabilityCondition":"Feature disabled"}}},
      {"id":"external-review","kind":"external","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"external","externalSource":"current-review","acceptanceProcedure":{"id":"external-review","procedure":"Inspect the current external review result.","expectedObservation":{"kind":"observation","text":"The review confirms the accepted input."},"phase":"preDelivery","boundary":"real","fixtures":[],"applicabilityCondition":"Feature disabled"}}}
    ]}]))
}
#[tokio::test]
async fn exact_manual_external_completion_preserves_history_and_requires_fresh_native_selection()
-> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    write_source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("completion-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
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
        receipt_id: "manual-spec".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("Spec manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,actor.subject,actor.session).await?;
    Box::pin(candidate_lifecycle(
        &board,
        &orch,
        adopted.card_id.as_str(),
        approved.revision,
        draft,
        actor,
    ))
    .await
}
async fn candidate_lifecycle(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    revision: u64,
    draft: &Draft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let mut plan = plan_mapping::plan(card, revision)?;
    for check in plan.checks.as_mut().ok_or("task Checks")? {
        check.criterion_id = None;
        check.owner_task_id = Some("task".into());
    }
    plan.ac_mappings = Some(vec![]);
    plan.acceptance_method_catalog = Some(catalog()?);
    let updated = Box::pin(board.update_plan(&plan)).await?;
    let input = completion_input(
        card,
        updated.revision,
        updated.plan_digest.clone().ok_or("Plan digest")?,
        draft,
    )?;
    let mapping = plan_map::ConfirmPlanMappingInput {
        receipt_id: "manual-plan".into(),
        card_id: card.into(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: input.expected_plan_digest.clone(),
        expected_manifest_digest: input.expected_manifest_digest.clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "manual-spec".into(),
    };
    assert!(
        board
            .confirm_cli_plan_mapping(&mapping, actor)
            .await
            .is_err()
    );
    let authored = updated.card.plan.as_ref().ok_or("Plan")?;
    assert_source_mutations_block(draft, authored)?;
    assert_completion_refusals(board, orch, &input, actor).await?;
    let receipt = board.complete_cli_method_catalog(&input, actor).await?;
    assert_eq!(receipt.source_bindings[0]["methodId"], "manual-review");
    assert_eq!(receipt.source_bindings[1]["methodId"], "external-review");
    assert_history_and_no_selection(orch, card, draft)?;
    assert_cold_completion(orch, &receipt, draft)?;
    let mapped = board.confirm_cli_plan_mapping(&mapping, actor).await?;
    assert_eq!(
        mapped.input.mapping_evidence["methodCompletionSubject"]["receiptId"],
        receipt.input.receipt_id
    );
    assert!(
        mapped.input.mapping_evidence["rows"]
            .as_array()
            .ok_or("rows")?
            .iter()
            .any(|r| r["verdict"] == "nativeCompletionConfirmed")
    );
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_history_and_no_selection(orch, card, draft)?;
    select_fresh_method(board, orch, &approved.card, actor).await?;
    Ok(())
}
fn completion_input(
    card: &str,
    revision: u64,
    digest: String,
    draft: &Draft,
) -> Result<completion::CompleteMethodsInput, Box<dyn std::error::Error>> {
    Ok(completion::CompleteMethodsInput {
        receipt_id: "manual-completion".into(),
        card_id: card.into(),
        expected_revision: i64::try_from(revision)?,
        expected_plan_digest: digest,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("Plan manifest")?
            .digest
            .clone(),
        expected_catalog_digest: legion_workflows::sha256_prefixed(&serde_json::to_vec(
            &catalog()?
        )?),
        expected_historical_digest: draft
            .historical_method_choices
            .as_ref()
            .ok_or("history snapshot")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        local_methods: vec![
            completion::LocalMethodFacts {
                criterion_id: "AC-01".into(),
                method_id: "manual-review".into(),
                phase: Phase::PreDelivery,
                boundary: Boundary::Real,
                fixtures: vec!["fixture:review".into()],
                route: completion::NativeMethodRoute::ManualHumanObservation,
                external_source: None,
            },
            completion::LocalMethodFacts {
                criterion_id: "AC-01".into(),
                method_id: "external-review".into(),
                phase: Phase::PreDelivery,
                boundary: Boundary::Real,
                fixtures: vec![],
                route: completion::NativeMethodRoute::ExternalHumanObservation,
                external_source: Some("current-review".into()),
            },
        ],
    })
}
fn assert_source_mutations_block(
    draft: &Draft,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> TestResult {
    let manifest = draft.plan_obligations.as_ref().ok_or("manifest")?;
    completion::validate_source_catalog(draft, manifest, plan)?;
    for failure in [
        "order",
        "id",
        "text",
        "expected",
        "tasks",
        "applicability",
        "phase",
        "boundary",
        "history-ref",
    ] {
        let mut changed = plan.clone();
        let entry = &mut changed
            .acceptance_method_catalog
            .as_mut()
            .ok_or("catalog")?[0];
        match failure {
            "order" => entry.methods.reverse(),
            "id" => entry.methods[0].id = "foreign".into(),
            "tasks" => entry.methods[0].task_ids = vec!["foreign".into()],
            "history-ref" => {
                entry.methods[1]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .external_ref = Some("historical://result".into());
            }
            _ => {
                let p = entry.methods[0]
                    .mapping
                    .as_mut()
                    .ok_or("ordinary mapping")?
                    .acceptance_procedure
                    .as_mut()
                    .ok_or("procedure")?;
                match failure {"text"=>p.procedure="Changed".into(),"expected"=>p.expected_observation=legion_contracts::workflow_board::WorkflowBoardExpectedObservation::Observation{text:"Changed".into()},"applicability"=>p.applicability_condition=None,"phase"=>p.phase=Phase::PostDelivery,_=>p.boundary=Boundary::Simulated}
            }
        }
        assert!(
            completion::validate_source_catalog(draft, manifest, &changed).is_err(),
            "{failure}"
        );
    }
    Ok(())
}
async fn assert_completion_refusals(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    input: &completion::CompleteMethodsInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    assert!(
        board
            .complete_cli_method_catalog(
                input,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "foreign"
                }
            )
            .await
            .is_err()
    );
    for failure in [
        "revision", "digest", "manifest", "catalog", "history", "facts", "route",
    ] {
        let mut bad = input.clone();
        match failure {
            "revision" => bad.expected_revision += 1,
            "digest" => bad.expected_plan_digest = "sha256:wrong".into(),
            "manifest" => bad.expected_manifest_digest = "sha256:wrong".into(),
            "catalog" => bad.expected_catalog_digest = "sha256:wrong".into(),
            "history" => bad.expected_historical_digest = "sha256:wrong".into(),
            "facts" => bad.local_methods.clear(),
            _ => {
                bad.local_methods[0].route =
                    completion::NativeMethodRoute::ExternalHumanObservation;
            }
        }
        assert!(
            board
                .complete_cli_method_catalog(&bad, actor)
                .await
                .is_err(),
            "{failure}"
        );
    }
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_cli_method_completions",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}
fn assert_history_and_no_selection(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    draft: &Draft,
) -> TestResult {
    let history = draft.historical_method_choices.as_ref().ok_or("history")?;
    let source = history.receipt.as_ref().ok_or("captured receipt")?;
    assert_eq!(
        source.entries[0].method_id.as_deref(),
        Some("external-review")
    );
    assert_eq!(
        source.entries[0].evidence_ref.as_deref(),
        Some("historical://result")
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_method_selections WHERE card_id=?1",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_ac_evidence WHERE card_id=?1",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}
async fn select_fresh_method(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let identity = card
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("catalog identity")?;
    let method = identity
        .methods
        .iter()
        .find(|m| m.method_id == "manual-review")
        .ok_or("method")?;
    board
        .select_acceptance_method_authenticated(
            &legion_contracts::workflow_board::SelectAcceptanceMethodInput {
                command_id: "fresh-native-choice".into(),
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
                method_id: "manual-review".into(),
                method_digest: method.method_digest.clone(),
            },
            actor.subject,
            actor.session,
        )
        .await?;
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        legion_persistence::workflow_board_repo::method_catalog::selected(
            &conn,
            card.summary.card_id.as_str(),
            "AC-01"
        )?
        .ok_or("selection")?
        .method_id,
        "manual-review"
    );
    plan_map::require_approved(&conn, card.summary.card_id.as_str())?;
    let status: String = conn.query_row(
        "SELECT status FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01'",
        [card.summary.card_id.as_str()],
        |r| r.get(0),
    )?;
    assert_eq!(status, "pending");
    conn.execute_batch("SAVEPOINT projection_drift")?;
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=json_set(acceptance_procedure_json,'$.procedure','Changed projection') WHERE card_id=?1",[card.summary.card_id.as_str()])?;
    assert!(plan_map::require_approved(&conn, card.summary.card_id.as_str()).is_err());
    conn.execute_batch("ROLLBACK TO projection_drift; RELEASE projection_drift")?;
    Ok(())
}

fn assert_cold_completion(
    orch: &legion_orchestrator::Orchestrator,
    receipt: &completion::CompletionReceipt,
    draft: &Draft,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |r| r.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    assert_eq!(
        completion::get(reopened.connection(), &receipt.input.receipt_id)?,
        Some(receipt.clone())
    );
    let import = legion_persistence::workflow_board_repo::get_cli_import_by_card(
        reopened.connection(),
        &receipt.input.card_id,
    )?
    .ok_or("import")?;
    let provenance: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
        serde_json::from_str(&import.import_provenance_json)?;
    assert_eq!(
        provenance
            .adoption
            .as_ref()
            .and_then(|d| d.historical_method_choices.as_ref()),
        draft.historical_method_choices.as_ref()
    );
    assert!(
        conn.execute(
            "UPDATE workflow_board_cli_method_completions SET record_json='{}' WHERE receipt_id=?1",
            [&receipt.input.receipt_id]
        )
        .is_err()
    );
    Ok(())
}
