use super::{TestResult, plan_mapping, write_preparation};
use legion_server_runtime::workflow_board_component_assurance::JSON_CONTRACT_SHA256;
use serde_json::{Value, json};
use std::{fs, path::Path};
#[path = "component_assurance_archive.rs"]
mod archive;
#[path = "component_assurance_knowledge.rs"]
mod knowledge;
#[path = "component_assurance_mixed.rs"]
mod mixed;
#[path = "verification_output_run.rs"]
mod output_run;
#[path = "component_assurance_projection.rs"]
mod projection;
#[path = "component_assurance_set.rs"]
mod set;
#[path = "component_assurance_ship.rs"]
mod ship;
pub(super) async fn prove_source_bound_mixed() -> TestResult {
    mixed::prove().await
}
pub(super) async fn prove_source_bound_component_set() -> TestResult {
    Box::pin(set::prove()).await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MethodCase {
    Sole,
    TaskAlternative,
}
#[derive(Clone, Copy)]
struct Context<'a> {
    orchestrator: &'a std::sync::Arc<legion_orchestrator::Orchestrator>,
    root: &'a Path,
    catalog: &'a Path,
    ship: bool,
    knowledge: bool,
    output_run: bool,
    method_case: MethodCase,
    output_client_manifest: Option<&'a Path>,
}

pub(super) async fn prove_source_bound_component() -> TestResult {
    Box::pin(prove_case(false, false, false, MethodCase::Sole)).await
}
pub(super) async fn prove_source_bound_component_ship() -> TestResult {
    Box::pin(prove_case(true, false, false, MethodCase::Sole)).await
}
pub(super) async fn prove_source_bound_knowledge() -> TestResult {
    Box::pin(prove_case(false, true, false, MethodCase::Sole)).await
}
pub(super) async fn prove_source_output_run() -> TestResult {
    Box::pin(prove_case(false, false, true, MethodCase::Sole)).await
}
async fn prove_case(
    ship: bool,
    knowledge: bool,
    output_run: bool,
    method_case: MethodCase,
) -> TestResult {
    let Some(catalog_path) = std::env::var_os("LEGIONCODE_WORKFLOW_COMPONENT_ASSET_CATALOG") else {
        eprintln!("NATIVE_ASSURANCE_PROOF unavailable: operator catalog not configured");
        return Ok(());
    };
    let (temp, orch, board, root) = super::setup_m2_board()?;
    let output_client_manifest = client_manifest(output_run);
    let operator_catalog = temp.path().join("operator-components.json");
    fs::copy(catalog_path, &operator_catalog)?;
    let board = board.with_component_asset_catalog(operator_catalog.clone());
    source_fixture(Path::new(&root), knowledge, output_run, method_case)?;
    let scan = board.preview_cli_import(&super::preview_input()?)?;
    let human = issue_operator(&orch)?;
    let actor = legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let compatibility = scan
        .adoption_compatibility
        .as_ref()
        .ok_or("compatibility")?;
    assert_pending(compatibility)?;
    let adopted = board.adopt_assessed_cli_draft_authenticated(&serde_json::from_value(json!({
        "expectedCompatibilityDigest":compatibility.compatibility_digest,
        "draft":{"source":{"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":scan.source_digest,
            "modelSelection":super::support::replay_model()},
        "preparationProposal":scan.spec_manifest[0].preparation_review.as_ref()
            .and_then(|review|review.native_preparation_proposal.clone()).ok_or("preparation proposal")?
    }}))?,actor.subject,actor.session)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|i| i.adoption.as_ref())
        .ok_or("draft")?;
    let selected = source_selection(draft)?;
    let preview_input = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":adopted.card_id,"source":selected}),
    )?;
    let preview = board.preview_cli_component_assurance(&preview_input)?;
    assert!(preview.binding_digest.is_none());
    let bind = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":adopted.card_id,"source":selected,
        "commandId":"bind-price","expectedRevision":adopted.revision,"expectedBindingDigest":null,"subject":preview.subject}),
    )?;
    reject_foreign_binding(&board, &bind, actor).await?;
    let bound = board.bind_cli_component_assurance(&bind, actor).await?;
    let catalog = bound.acceptance_method_catalog.ok_or("bound catalog")?;
    let binding = bound.binding_digest.ok_or("binding")?;
    let spec = legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
        receipt_id:"assurance-spec".into(), card_id:adopted.card_id.to_string(),expected_revision:i64::try_from(bound.card_revision)?,
        expected_spec_digest:adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest:draft.spec_obligations.as_ref().ok_or("Spec manifest")?.digest.clone(),predecessor_receipt_id:None,
    };
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved = board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":adopted.card_id,
        "expectedRevision":bound.card_revision,"expectedDigest":spec.expected_spec_digest}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    reject_binding(&board, &bind, actor).await?;
    if method_case == MethodCase::TaskAlternative
        && mixed::retain_client_seed(
            temp.path(),
            Path::new(&root),
            &operator_catalog,
            &approved.card,
        )?
    {
        let _ = temp.keep();
        return Ok(());
    }
    let result = Box::pin(approve_and_run(
        &board,
        &adopted.card_id,
        approved.revision,
        draft,
        actor,
        (selected, binding, catalog),
        Context {
            orchestrator: &orch,
            root: Path::new(&root),
            catalog: &operator_catalog,
            ship,
            knowledge,
            output_run,
            method_case,
            output_client_manifest: output_client_manifest.as_deref(),
        },
    ))
    .await;
    retain_fixture(temp, result, output_client_manifest.is_some())
}

fn issue_operator(
    orchestrator: &legion_orchestrator::Orchestrator,
) -> Result<legion_persistence::auth_mutations::IssuedSession, Box<dyn std::error::Error>> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        &conn,
        legion_persistence::auth_mutations::IssueSessionInput::default()
            .with_subject("assurance-owner"),
    )?)
}

fn source_selection(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSelection,
    Box<dyn std::error::Error>,
> {
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or("assurance manifest")?;
    let plan = manifest
        .records
        .iter()
        .find(|r| r.source_path.ends_with("assurance-plan.yaml"))
        .ok_or("plan record")?;
    let method = manifest
        .records
        .iter()
        .find(|r| r.source_pointer == "/acceptanceMappings/0")
        .ok_or("method record")?;
    Ok(serde_json::from_value(
        json!({"planKey":plan.key,"methodKey":method.key,"criterionId":"AC-01",
        "methodId":"price-method","validatorId":"native-price","assetEntryId":"local-json"}),
    )?)
}

fn source(root: &Path) -> TestResult {
    source_case(root, false, false)
}
fn source_fixture(
    root: &Path,
    knowledge: bool,
    output_run: bool,
    method_case: MethodCase,
) -> TestResult {
    source_case(root, knowledge, output_run)?;
    if method_case == MethodCase::TaskAlternative {
        mixed::source(root)?;
    }
    Ok(())
}
fn source_case(root: &Path, knowledge: bool, output_run: bool) -> TestResult {
    let mut preparation = plan_mapping::source_document(root)?;
    preparation["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],
        "methods":[{"id":"price-method","kind":"assurance","validatorId":"native-price",
            "expectedObservation":"The supplied product JSON has a positive price."}]}]);
    if output_run {
        output_run::source(root, &mut preparation)?;
    }
    write_preparation(root, &preparation)?;
    fs::create_dir_all(root.join("data"))?;
    fs::write(root.join("data/product.json"), br#"{"price":10}"#)?;
    let mut plan = json!({"schemaVersion":"legion-cli-assurance-plan/v1","specId":"spec-integrity",
        "acceptanceIds":["AC-01"],"taskIds":["task"],
        "security":{"mode":"adapter-default","sources":[],"sinks":[],"transformations":[],"tasks":[],"externalCalls":[]},
        "knowledge":[],"validators":[{"id":"native-price","extensionRef":"extension:json-contract",
            "extensionCheckId":"json-contract","componentSha256":JSON_CONTRACT_SHA256,
            "inputUnitIds":[],"inputFiles":["data/product.json"],"acceptanceIds":["AC-01"],
            "configuration":{"assertions":[{"id":"price-positive","predicate":{"file":"data/product.json",
                "pointer":"/price","op":"gt","expected":0}}]}}],"delivery":{"artifacts":[]}});
    if knowledge {
        knowledge::declare(&mut plan);
        let task_path = root.join(".legion-cli/tasks/task.md");
        let task = fs::read_to_string(&task_path)?
            .replace(
                "filesAllowed: [src/input.rs]",
                "filesAllowed: [src/input.rs, data/result.json]",
            )
            .replace(
                "expectedArtifacts: []",
                "expectedArtifacts: [data/result.json]",
            );
        fs::write(task_path, task)?;
    }
    fs::write(
        root.join(".legion-cli/workflow/assurance-plan.yaml"),
        yaml(&plan)?,
    )?;
    Ok(())
}

fn yaml(value: &Value) -> Result<String, Box<dyn std::error::Error>> {
    value
        .as_object()
        .ok_or("source object")?
        .iter()
        .map(|(key, value)| Ok(format!("{key}: {}\n", serde_json::to_string(value)?)))
        .collect()
}

async fn approve_and_run(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
    bound: (
        legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSelection,
        String,
        Vec<legion_contracts::workflow_board::AcceptanceMethodCatalogEntry>,
    ),
    context: Context<'_>,
) -> TestResult {
    let (selected, binding, catalog) = bound;
    let detail = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    let suggestion = detail
        .cli_adoption_review
        .ok_or("review")?
        .suggested_plan
        .ok_or("suggested Plan")?;
    let mut input = plan_mapping::plan(card.as_str(), revision)?;
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.granularity = suggestion.granularity;
    input.checks = Some(task_checks(&suggestion.tasks)?);
    input.tasks = Some(suggestion.tasks);
    input.ac_mappings = Some(
        suggestion
            .ac_mappings
            .into_iter()
            .filter(|mapping| mapping.criterion_id != "AC-01")
            .collect(),
    );
    input.preparation_artifacts = suggestion.preparation_artifacts;
    input.acceptance_method_catalog = Some(catalog);
    if context.method_case == MethodCase::TaskAlternative {
        mixed::author(&mut input)?;
    }
    let saved = board.update_plan(&input).await?;
    if context.method_case == MethodCase::TaskAlternative {
        mixed::complete(board, card, &saved, draft, actor).await?;
    }
    assert!(
        board
            .approve_plan_authenticated(
                &serde_json::from_value(json!({"cardId":card,
        "expectedRevision":saved.revision}))?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    let confirmation = legion_persistence::workflow_board_repo::cli_adoption_plan_mapping::ConfirmPlanMappingInput {
        receipt_id:"assurance-plan".into(),card_id:card.to_string(),expected_revision:i64::try_from(saved.revision)?,
        expected_plan_digest:saved.plan_digest.ok_or("Plan digest")?,
        expected_manifest_digest:draft.plan_obligations.as_ref().ok_or("Plan manifest")?.digest.clone(),
        predecessor_receipt_id:None,spec_receipt_id:"assurance-spec".into(),
    };
    board.confirm_cli_plan_mapping(&confirmation, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,
        "expectedRevision":saved.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Box::pin(select_and_run(
        board,
        &approved.card,
        actor,
        selected,
        binding,
        context,
    ))
    .await
}

fn task_checks(
    tasks: &[legion_contracts::workflow_board::WorkflowBoardTaskContract],
) -> Result<
    Vec<legion_contracts::workflow_board::WorkflowBoardPlannedCheck>,
    Box<dyn std::error::Error>,
> {
    let mut checks = Vec::new();
    for task in tasks {
        for (index, argv) in task
            .verification_commands
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            checks.push(serde_json::from_value(
                json!({"id":format!("{}-command-{index}",task.task_id),
                "ownerTaskId":task.task_id,"argv":argv,"description":"exit code 0"}),
            )?);
        }
    }
    Ok(checks)
}

async fn select_and_run(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card_detail: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
    selected: legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSelection,
    binding: String,
    context: Context<'_>,
) -> TestResult {
    let card = &card_detail.summary.card_id;
    let current = if context.method_case == MethodCase::TaskAlternative {
        Box::pin(mixed::check_alternative(board, card_detail, actor, context)).await?
    } else {
        card_detail.clone()
    };
    let card_detail = &current;
    let before_choice = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"source":selected,
        "commandId":"unselected-price","expectedRevision":card_detail.summary.revision,"expectedBindingDigest":binding}),
    )?;
    assert!(
        board
            .run_cli_component_assurance(&before_choice, actor)
            .await
            .is_err()
    );
    let choice = assurance_choice(card_detail)?;
    let chosen = board
        .select_acceptance_method_authenticated(&choice, actor.subject, actor.session)
        .await?;
    let _: legion_contracts::workflow_board::WorkflowCardDetail =
        serde_json::from_value(serde_json::to_value(&chosen.card)?)?;
    refuse_manual(board, &chosen.card, actor).await?;
    let run = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"source":selected,
        "commandId":"run-price","expectedRevision":chosen.card.summary.revision,"expectedBindingDigest":binding}),
    )?;
    let result = board.run_cli_component_assurance(&run, actor).await?;
    assert_eq!(
        result.phase,
        legion_contracts::workflow_board::WorkflowBoardComponentAssurancePhase::Settled
    );
    assert_eq!(
        result.outcome.as_ref().ok_or("outcome")?.result,
        legion_contracts::workflow_board::WorkflowBoardComponentAssuranceVerdict::Passed
    );
    projection::prove(board, card, context)?;
    if context.output_run {
        if let Some(manifest) = context.output_client_manifest {
            return output_run::retain_client_seed(board, card, context, manifest);
        }
        return Box::pin(output_run::prove(board, card, actor, context)).await;
    }
    if context.knowledge {
        return Box::pin(knowledge::prove(
            board, card, actor, selected, binding, context, &result,
        ))
        .await;
    }
    if context.ship {
        return Box::pin(ship::prove(board, card, actor, context)).await;
    }
    Box::pin(reselect_clears_pass(
        board,
        card,
        actor,
        &chosen.selection.selection_id,
        choice,
        context.orchestrator,
    ))
    .await?;
    Box::pin(changed_input_fails(
        board,
        card,
        actor,
        selected,
        binding,
        context.root,
    ))
    .await?;
    archive::assert_generated(context.orchestrator, card)?;
    eprintln!(
        "NATIVE_ASSURANCE_PROOF settled real pinned JSON component, source-bound native selection"
    );
    Ok(())
}

async fn reselect_clears_pass(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
    previous_epoch: &str,
    mut fresh: legion_contracts::workflow_board::SelectAcceptanceMethodInput,
    orchestrator: &legion_orchestrator::Orchestrator,
) -> TestResult {
    let old_evidence = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::workflow_board_repo::get_card_planning_detail(&conn, card.as_str())?
            .ac_evidence
            .into_iter()
            .find(|row| row.criterion_id == "AC-01")
            .ok_or("old evidence")?
    };
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    assert_eq!(
        serde_json::to_value(
            current
                .ac_observations
                .iter()
                .find(|o| o.criterion_id == "AC-01")
                .ok_or("AC")?
                .status
        )?,
        json!("pass")
    );
    fresh.command_id = "choose-assurance-again".into();
    fresh.expected_revision = current.summary.revision;
    let reselection = board
        .select_acceptance_method_authenticated(&fresh, actor.subject, actor.session)
        .await?;
    assert_ne!(previous_epoch, reselection.selection.selection_id);
    assert_eq!(
        serde_json::to_value(
            reselection
                .card
                .ac_observations
                .iter()
                .find(|o| o.criterion_id == "AC-01")
                .ok_or("AC")?
                .status
        )?,
        json!("pending")
    );
    {
        use legion_persistence::workflow_board_repo::{
            self as repo, cli_component_assurance as store,
        };
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        let card = repo::get_card_detail(&conn, card.as_str())?.card;
        let binding = store::current_binding(&conn, &card.card_id)?.ok_or("binding")?;
        assert!(
            repo::component_assurance_evidence::current_pass(
                &conn,
                &card,
                &binding,
                &old_evidence
            )?
            .is_none()
        );
    }
    Ok(())
}

async fn changed_input_fails(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
    source: legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSelection,
    binding: String,
    root: &Path,
) -> TestResult {
    fs::write(root.join("data/product.json"), br#"{"price":-1}"#)?;
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    let input = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"source":source,
        "commandId":"run-negative-price","expectedRevision":current.summary.revision,"expectedBindingDigest":binding}),
    )?;
    let receipt = board.run_cli_component_assurance(&input, actor).await?;
    assert_eq!(
        receipt.outcome.ok_or("failed outcome")?.result,
        legion_contracts::workflow_board::WorkflowBoardComponentAssuranceVerdict::Failed
    );
    Ok(())
}

async fn refuse_manual(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> TestResult {
    let error=board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({
        "cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"criterionId":"AC-01",
        "verdict":"pass","note":"Human attempts to substitute a pass","boundary":"real"
    }))?,actor.subject,actor.session).await.expect_err("human verdict cannot satisfy assurance");
    assert!(
        error.message.to_lowercase().contains("assurance"),
        "{}",
        error.message
    );
    Ok(())
}

fn assert_pending(
    value: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibility,
) -> TestResult {
    assert_eq!(
        serde_json::to_value(value.verdict)?,
        json!("needsNativeInput")
    );
    Ok(())
}

fn client_manifest(output_run: bool) -> Option<std::path::PathBuf> {
    output_run
        .then(|| std::env::var_os("LEGIONCODE_TEST_OUTPUT_CLIENT_FIXTURE_MANIFEST"))
        .flatten()
        .map(std::path::PathBuf::from)
}

fn retain_fixture(temp: tempfile::TempDir, result: TestResult, retain: bool) -> TestResult {
    if result.is_ok() && retain {
        let _ = temp.keep();
    }
    result
}

async fn reject_foreign_binding(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    bind: &legion_contracts::workflow_board::WorkflowBoardBindComponentAssuranceInput,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> TestResult {
    assert!(
        board
            .bind_cli_component_assurance(
                bind,
                legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-an-authenticated-session",
                }
            )
            .await
            .is_err()
    );
    Ok(())
}
async fn reject_binding(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    bind: &legion_contracts::workflow_board::WorkflowBoardBindComponentAssuranceInput,
    actor: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> TestResult {
    assert!(
        board
            .bind_cli_component_assurance(bind, actor)
            .await
            .is_err()
    );
    Ok(())
}

fn assurance_choice(
    card_detail: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> Result<legion_contracts::workflow_board::SelectAcceptanceMethodInput, Box<dyn std::error::Error>>
{
    let identity = card_detail
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("catalog identity")?;
    let method = identity
        .methods
        .iter()
        .find(|m| m.method_id == "price-method")
        .ok_or("assurance method")?;
    Ok(
        legion_contracts::workflow_board::SelectAcceptanceMethodInput {
            command_id: "choose-assurance".into(),
            card_id: card_detail.summary.card_id.clone(),
            expected_revision: card_detail.summary.revision,
            expected_plan_approval_id: card_detail
                .plan_approval
                .as_ref()
                .ok_or("Plan approval")?
                .id
                .to_string(),
            catalog_digest: identity.catalog_digest.clone(),
            criterion_id: "AC-01".into(),
            method_id: "price-method".into(),
            method_digest: method.method_digest.clone(),
        },
    )
}
