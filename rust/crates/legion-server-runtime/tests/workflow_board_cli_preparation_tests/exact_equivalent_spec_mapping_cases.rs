use super::*;

#[tokio::test]
async fn exact_equivalent_spec_mapping_enables_only_native_spec_approval() -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_spec_mapping as mapping, decision_delegation::DecisionPrincipal,
    };
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    write_equivalent_spec_source(root)?;
    knowledge_mapping::prepare(&board, root)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let input = legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?,
        preparation_proposal: preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|r| r.native_preparation_proposal.clone())
            .ok_or("proposal")?,
    };
    let human = knowledge_mapping::issue_human(&orch)?;
    let adopted = board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|p| p.adoption.as_ref())
        .ok_or("adoption")?;
    let confirm = mapping::ConfirmSpecMappingInput {
        receipt_id: "operative-spec-map".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert_mapping_authority_and_forgery(
            &conn,
            &confirm,
            &human.subject,
            &human.session_id,
            &draft.adopted_at,
        )?;
        let card = legion_persistence::workflow_board_repo::get_card_detail(
            &conn,
            adopted.card_id.as_str(),
        )?;
        knowledge_mapping::assert_foreign_consumers(&card.card, draft)?;
        legion_persistence::workflow_board_repo::validate_spec_approval_m2_readiness(
            &conn,
            adopted.card_id.as_str(),
            &card.card.spec_json,
        )?;
    }
    let principal = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let mut runtime_confirm = confirm.clone();
    runtime_confirm.receipt_id = "runtime-confirmed".into();
    runtime_confirm.predecessor_receipt_id = Some("confirmed-after-copy".into());
    knowledge_mapping::assert_source_refusals(&board, root, &runtime_confirm, principal).await?;
    let mut wrong_subject = runtime_confirm.clone();
    wrong_subject.expected_spec_digest = "sha256:wrong".into();
    assert!(
        board
            .confirm_cli_spec_mapping(&wrong_subject, principal)
            .await
            .is_err()
    );
    board
        .confirm_cli_spec_mapping(&runtime_confirm, principal)
        .await?;
    let current = Box::pin(confirm_after_native_spec_edit(
        &board,
        &orch,
        &runtime_confirm,
        principal,
    ))
    .await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":current.expected_revision,"expectedDigest":current.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    assert_eq!(
        approved.card.summary.stage,
        legion_contracts::workflow_board::WorkflowBoardStage::Plan
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_spec_mapping_approval_ancestry(&conn, adopted.card_id.as_str(), draft)?;
    Ok(())
}

#[tokio::test]
async fn source_bound_component_assurance_uses_trusted_local_runtime() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component()).await
}

#[tokio::test]
async fn source_bound_component_assurance_preserves_task_check_alternative() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_mixed()).await
}

#[tokio::test]
async fn source_bound_component_assurance_set_requires_every_independent_validator() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component_set()).await
}

#[tokio::test]
async fn source_bound_component_assurance_ships_only_with_current_assets() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component_ship()).await
}

#[tokio::test]
async fn source_bound_component_assurance_observes_exact_whole_file_knowledge() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_knowledge()).await
}

#[tokio::test]
async fn source_bound_cli_verification_output_runs_only_explicit_owned_command() -> TestResult {
    Box::pin(component_assurance::prove_source_output_run()).await
}

#[test]
fn policy2_takeover_recovery_before_commit_is_atomic() -> TestResult {
    takeover_recovery::before_commit()
}

#[cfg(windows)]
#[test]
fn policy2_takeover_recovery_after_commit_partial_projection_is_durable() -> TestResult {
    takeover_recovery::partial_projection()
}

#[tokio::test]
async fn source_parent_relation_survives_native_plan_without_invented_dependency() -> TestResult {
    Box::pin(task_hierarchy::prove_parent_mapping()).await
}

#[test]
fn source_parent_cycle_refuses_native_takeover() -> TestResult {
    task_hierarchy::prove_cycle_refusal()
}

#[test]
fn source_parent_foreign_scope_refuses_native_takeover_without_owner() -> TestResult {
    task_hierarchy::prove_foreign_refusal()
}
