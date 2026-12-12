use super::*;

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
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":crate::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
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
    let adopted=board.adopt_assessed_cli_draft_authenticated(&legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput{draft:WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":crate::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},expected_compatibility_digest:compatibility},&human.subject,&human.session_id)?;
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
