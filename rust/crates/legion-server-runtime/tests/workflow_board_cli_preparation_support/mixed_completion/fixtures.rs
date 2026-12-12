use super::*;

pub(super) fn assert_saved_mixed_projection(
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

pub(super) async fn select_integrated_latest(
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
