use super::*;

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
    let adopted=board.adopt_assessed_cli_draft_authenticated(&legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput{draft:WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},expected_compatibility_digest:compatibility},&human.subject,&human.session_id)?;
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
