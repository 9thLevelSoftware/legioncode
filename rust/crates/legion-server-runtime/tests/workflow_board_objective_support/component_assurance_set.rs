use super::{
    Context, TestResult, issue_operator, plan_mapping, ship, task_checks, write_preparation,
};
use legion_contracts::{
    ids::WorkflowCardId,
    workflow_board::{
        WorkflowBoardCliAdoptionDraft as Draft,
        WorkflowBoardComponentAssuranceSelection as Selection,
        WorkflowBoardComponentAssuranceSetState as State,
        WorkflowBoardComponentAssuranceVerdict as Verdict,
    },
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, path::Path};
pub(super) async fn prove() -> TestResult {
    let Some(path) = std::env::var_os("LEGIONCODE_WORKFLOW_COMPONENT_ASSET_CATALOG") else {
        eprintln!("MULTI_ASSURANCE_PROOF unavailable: operator catalog not configured");
        return Ok(());
    };
    let (temp, orch, board, root) = super::super::setup_m2_board()?;
    let catalog = temp.path().join("operator-components.json");
    fs::copy(path, &catalog)?;
    let board = board.with_component_asset_catalog(catalog.clone());
    source(Path::new(&root))?;
    let scan = board.preview_cli_import(&super::super::preview_input()?)?;
    let human = issue_operator(&orch)?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let compatibility = scan
        .adoption_compatibility
        .as_ref()
        .ok_or("compatibility")?;
    assert_eq!(
        json!(compatibility.verdict),
        json!("needsNativeInput"),
        "{}",
        serde_json::to_string(compatibility)?
    );
    let adopted=board.adopt_assessed_cli_draft_authenticated(&serde_json::from_value(json!({"expectedCompatibilityDigest":compatibility.compatibility_digest,"draft":{"source":{"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":scan.source_digest,"modelSelection":super::super::support::replay_model()},"preparationProposal":scan.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?}}))?,actor.subject,actor.session)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("draft")?;
    let selections = selections(draft)?;
    let bound = bind(
        &board,
        &adopted.card_id,
        adopted.revision,
        &selections,
        actor,
    )
    .await?;
    let spec = repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "set-spec".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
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
    Box::pin(approve_plan(
        &board,
        &adopted.card_id,
        approved.revision,
        draft,
        &bound,
        actor,
    ))
    .await?;
    Box::pin(run_all(
        &board,
        &orch,
        &adopted.card_id,
        &selections,
        &bound,
        actor,
        Path::new(&root),
    ))
    .await?;
    Box::pin(ship::prove(
        &board,
        &adopted.card_id,
        actor,
        Context {
            orchestrator: &orch,
            root: Path::new(&root),
            catalog: &catalog,
            ship: true,
            knowledge: false,
            output_run: false,
            method_case: super::MethodCase::Sole,
            output_client_manifest: None,
        },
    ))
    .await?;
    super::archive::assert_generated_set(&orch, &adopted.card_id)?;
    Ok(())
}
fn source(root: &Path) -> TestResult {
    super::source(root)?;
    let spec = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    let text = fs::read_to_string(&spec)?.replace(
        "---\nContext.",
        "  - id: AC-02\n    statement: Preserve currency identity\n---\nContext.",
    );
    fs::write(spec, text)?;
    let mut prep = plan_mapping::source_document(root)?;
    let text = fs::read_to_string(root.join(".legion-cli/specs/spec-integrity/SPEC.md"))?.replace(
        "---\nContext.",
        "  - id: AC-02\n    statement: Preserve currency identity\n---\nContext.",
    );
    fs::write(root.join(".legion-cli/specs/spec-integrity/SPEC.md"), text)?;
    prep["specArtifacts"][1]["fields"]["acceptanceIds"] = json!("AC-01, AC-02");
    prep["strategy"]["outcomes"][0]["acceptanceIds"] = json!(["AC-01", "AC-02"]);
    prep["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methods":[{"id":"price-method","kind":"assurance","validatorId":"native-price","expectedObservation":"Positive price"}]},{"criterionId":"AC-02","taskIds":["task"],"methods":[{"id":"currency-method","kind":"assurance","validatorId":"native-currency","expectedObservation":"USD currency"}]}]);
    write_preparation(root, &prep)?;
    let file = root.join(".legion-cli/workflow/assurance-plan.yaml");
    let mut plan = read_fixture_yaml(&file)?;
    plan["acceptanceIds"] = json!(["AC-01", "AC-02"]);
    let mut second = plan["validators"][0].clone();
    second["id"] = json!("native-currency");
    second["acceptanceIds"] = json!(["AC-02"]);
    second["configuration"] = json!({"assertions":[{"id":"currency-usd","predicate":{"file":"data/product.json","pointer":"/currency","op":"eq","expected":"USD"}}]});
    plan["validators"]
        .as_array_mut()
        .ok_or("validators")?
        .push(second);
    fs::write(file, super::yaml(&plan)?)?;
    fs::write(
        root.join("data/product.json"),
        br#"{"price":10,"currency":"EUR"}"#,
    )?;
    Ok(())
}
fn selections(draft: &Draft) -> Result<Vec<Selection>, Box<dyn std::error::Error>> {
    Ok(
        legion_server_runtime::workflow_board_component_assurance::factory::draft_selections(
            draft,
        )?
        .into_iter()
        .map(|selection| Selection {
            plan_key: selection.plan_key,
            method_key: selection.method_key,
            criterion_id: selection.criterion_id,
            method_id: selection.method_id,
            validator_id: selection.validator_id,
            asset_entry_id: "local-json".into(),
        })
        .collect(),
    )
}
async fn bind(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    revision: u64,
    source: &[Selection],
    actor: DecisionPrincipal<'_>,
) -> Result<State, Box<dyn std::error::Error>> {
    let mut preview_input =
        serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card,"source":source}))?;
    let preview = board.preview_cli_component_assurance_set(&preview_input)?;
    assert!(preview.set_digest.is_none());
    assert_eq!(preview.acceptance_method_catalog.len(), 0);
    preview_input.source.reverse();
    assert!(
        board
            .preview_cli_component_assurance_set(&preview_input)
            .is_err()
    );
    preview_input.source.pop();
    assert!(
        board
            .preview_cli_component_assurance_set(&preview_input)
            .is_err()
    );
    let input = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"source":source,"commandId":"bind-complete-set","expectedRevision":revision,"expectedSetDigest":null,"expectedBindingDigest":null,"subjects":preview.members.iter().map(|member|&member.subject).collect::<Vec<_>>()}),
    )?;
    assert!(
        board
            .bind_cli_component_assurance_set(
                &input,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "untrusted-session"
                }
            )
            .await
            .is_err()
    );
    let mut tampered:legion_contracts::workflow_board::WorkflowBoardBindComponentAssuranceSetInput=input.clone();
    tampered.subjects.reverse();
    assert!(
        board
            .bind_cli_component_assurance_set(&tampered, actor)
            .await
            .is_err()
    );
    let bound = board
        .bind_cli_component_assurance_set(&input, actor)
        .await?;
    assert_eq!(bound.members.len(), 2);
    assert_eq!(bound.acceptance_method_catalog.len(), 2);
    let replay = board
        .bind_cli_component_assurance_set(&input, actor)
        .await?;
    assert_eq!(bound.set_digest, replay.set_digest);
    assert_eq!(bound.members, replay.members);
    Ok(bound)
}
async fn approve_plan(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    revision: u64,
    draft: &Draft,
    bound: &State,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let suggestion = detail
        .cli_adoption_review
        .ok_or("review")?
        .suggested_plan
        .ok_or("suggestion")?;
    assert_eq!(
        suggestion.acceptance_method_catalog.as_ref().map(Vec::len),
        Some(2)
    );
    let mut input = plan_mapping::plan(card.as_str(), revision)?;
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.granularity = suggestion.granularity;
    input.checks = Some(task_checks(&suggestion.tasks)?);
    input.tasks = Some(suggestion.tasks);
    input.ac_mappings = Some(Vec::new());
    input.preparation_artifacts = suggestion.preparation_artifacts;
    input.acceptance_method_catalog = Some(bound.acceptance_method_catalog.clone());
    let saved = board.update_plan(&input).await?;
    board
        .confirm_cli_plan_mapping(
            &repo::cli_adoption_plan_mapping::ConfirmPlanMappingInput {
                receipt_id: "set-plan".into(),
                card_id: card.to_string(),
                expected_revision: i64::try_from(saved.revision)?,
                expected_plan_digest: saved.plan_digest.ok_or("Plan digest")?,
                expected_manifest_digest: draft
                    .plan_obligations
                    .as_ref()
                    .ok_or("manifest")?
                    .digest
                    .clone(),
                predecessor_receipt_id: None,
                spec_receipt_id: "set-spec".into(),
            },
            actor,
        )
        .await?;
    board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":saved.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Ok(())
}
async fn choose(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    source: &Selection,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let identity = detail
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("catalog identity")?;
    let method = identity
        .methods
        .iter()
        .find(|method| {
            method.criterion_id == source.criterion_id && method.method_id == source.method_id
        })
        .ok_or("method")?;
    board.select_acceptance_method_authenticated(&serde_json::from_value(json!({"commandId":format!("choose-{}",source.criterion_id),"cardId":card,"expectedRevision":detail.summary.revision,"expectedPlanApprovalId":detail.plan_approval.as_ref().ok_or("approval")?.id,"catalogDigest":identity.catalog_digest,"criterionId":source.criterion_id,"methodId":source.method_id,"methodDigest":method.method_digest}))?,actor.subject,actor.session).await?;
    Ok(())
}
async fn run_all(
    board: &ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &WorkflowCardId,
    source: &[Selection],
    bound: &State,
    actor: DecisionPrincipal<'_>,
    root: &Path,
) -> TestResult {
    choose(board, card, &source[0], actor).await?;
    choose(board, card, &source[1], actor).await?;
    for (index, expected) in [Verdict::Passed, Verdict::Failed].into_iter().enumerate() {
        let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
        let input = serde_json::from_value(
            json!({"projectId":"proj-board-1","cardId":card,"source":source[index],"commandId":format!("run-set-{index}"),"expectedRevision":detail.summary.revision,"expectedBindingDigest":bound.members[index].binding_digest}),
        )?;
        let receipt = board.run_cli_component_assurance(&input, actor).await?;
        assert_eq!(receipt.outcome.as_ref().ok_or("outcome")?.result, expected);
        let replay = board.run_cli_component_assurance(&input, actor).await?;
        assert_eq!(receipt, replay);
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let detail = repo::get_card_planning_detail(&conn, card.as_str())?;
        if index == 0 {
            reject_cross_criterion_receipt(&conn, &detail.card_detail.card)?;
        }
        assert!(
            repo::component_assurance_evidence::require_current_pass(
                &conn,
                &detail.card_detail.card
            )
            .is_err()
        );
    }
    fs::write(
        root.join("data/product.json"),
        br#"{"price":10,"currency":"USD"}"#,
    )?;
    // Both packets bind the shared file, so restore fresh evidence for both members.
    for index in 0..2 {
        let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
        let receipt=board.run_cli_component_assurance(&serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card,"source":source[index],"commandId":format!("run-restored-{index}"),"expectedRevision":detail.summary.revision,"expectedBindingDigest":bound.members[index].binding_digest}))?,actor).await?;
        assert_eq!(
            receipt.outcome.as_ref().ok_or("outcome")?.result,
            Verdict::Passed
        );
    }
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let detail = repo::get_card_planning_detail(&conn, card.as_str())?;
    assert_eq!(
        repo::component_assurance_evidence::require_current_pass(&conn, &detail.card_detail.card)?
            .len(),
        2
    );
    Ok(())
}
fn reject_cross_criterion_receipt(
    conn: &rusqlite::Connection,
    card: &repo::types::CardRow,
) -> TestResult {
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE workflow_board_ac_evidence SET(status,evidence_ref,evidence_digest,product_snapshot_digest,observation_note,observed_by,observed_at,observed_boundary)=(SELECT status,evidence_ref,evidence_digest,product_snapshot_digest,observation_note,observed_by,observed_at,observed_boundary FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01') WHERE card_id=?1 AND criterion_id='AC-02'",[&card.card_id])?;
    assert_eq!(
        tx.query_row(
            "SELECT COUNT(*) FROM workflow_board_ac_evidence WHERE card_id=?1 AND status='pass'",
            [&card.card_id],
            |r| r.get::<_, u64>(0)
        )?,
        2
    );
    assert!(repo::component_assurance_evidence::require_current_pass(&tx, card).is_err());
    tx.rollback()?;
    Ok(())
}

fn read_fixture_yaml(path: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let text = fs::read_to_string(path)?;
    let mut value = serde_json::Map::new();
    for line in text.lines() {
        let (key, json) = line.split_once(':').ok_or("fixture YAML field")?;
        value.insert(key.into(), serde_json::from_str(json.trim())?);
    }
    Ok(Value::Object(value))
}
