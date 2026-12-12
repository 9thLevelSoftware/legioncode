use super::*;

pub(super) async fn reselect_clears_pass(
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

pub(super) async fn changed_input_fails(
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

pub(super) async fn refuse_manual(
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

pub(super) fn assert_pending(
    value: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibility,
) -> TestResult {
    assert_eq!(
        serde_json::to_value(value.verdict)?,
        json!("needsNativeInput")
    );
    Ok(())
}

pub(super) fn client_manifest(output_run: bool) -> Option<std::path::PathBuf> {
    output_run
        .then(|| std::env::var_os("LEGIONCODE_TEST_OUTPUT_CLIENT_FIXTURE_MANIFEST"))
        .flatten()
        .map(std::path::PathBuf::from)
}

pub(super) fn retain_fixture(
    temp: tempfile::TempDir,
    result: TestResult,
    retain: bool,
) -> TestResult {
    if result.is_ok() && retain {
        let _ = temp.keep();
    }
    result
}

pub(super) async fn reject_foreign_binding(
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

pub(super) async fn reject_binding(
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

pub(super) fn assurance_choice(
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
