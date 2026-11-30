use super::{TestResult, plan_mapping, preview_input, setup_m2_board};
use legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput;
use legion_persistence::workflow_board_repo::{
    cli_adoption_spec_mapping::ConfirmSpecMappingInput, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};

pub(super) async fn prove_source_only_drift() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("source-guard-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput {source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?, preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("adoption")?;
    let mapping = ConfirmSpecMappingInput {
        receipt_id: "source-bound-spec".into(),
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
    board
        .confirm_cli_spec_mapping(
            &mapping,
            DecisionPrincipal {
                subject: &human.subject,
                session: &human.session_id,
            },
        )
        .await?;
    let native = root
        .join(".legion/workflows")
        .join(adopted.card_id.as_str())
        .join("spec.md");
    let native_before = fs::read(&native)?;
    let source = root.join(".legion-cli/tasks/task.md");
    let original = fs::read(&source)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\nExternal CLI-only task note\n");
    fs::write(&source, changed)?;
    assert_eq!(fs::read(&native)?, native_before);
    let input = serde_json::from_value(
        json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":mapping.expected_spec_digest}),
    )?;
    let denied = board
        .approve_spec_authenticated(&input, &human.subject, &human.session_id)
        .await
        .err()
        .ok_or("CLI-only source drift unexpectedly acquired native Spec approval")?;
    assert!(
        denied.message.contains("CLI source has changed"),
        "{}",
        denied.message
    );
    assert_eq!(fs::read(&native)?, native_before);
    fs::write(source, original)?;
    let stale = root.join(".legion-cli/index/engine.lock");
    fs::write(
        &stale,
        r#"{"pid":999999,"runId":"dead-run","startedAt":"2026-01-01T00:00:00Z"}"#,
    )?;
    let denied = board
        .approve_spec_authenticated(&input, &human.subject, &human.session_id)
        .await
        .err()
        .ok_or("Stale CLI engine claim unexpectedly permitted native approval")?;
    assert!(
        denied.message.contains("stale CLI engine claim"),
        "{}",
        denied.message
    );
    fs::remove_file(stale)?;
    let approved = board
        .approve_spec_authenticated(&input, &human.subject, &human.session_id)
        .await?;
    assert_eq!(
        approved.card.summary.stage,
        legion_contracts::workflow_board::WorkflowBoardStage::Plan
    );
    Ok(())
}
