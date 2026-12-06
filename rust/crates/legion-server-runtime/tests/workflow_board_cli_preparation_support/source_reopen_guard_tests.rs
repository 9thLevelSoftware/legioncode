use super::*;
pub(super) async fn prove(context: &Context, revision: u64) -> TestResult {
    let id = &context.receipt.subject.card_id;
    let directory = context.root.join(".legion/workflows").join(id.as_str());
    let before = fs::read(directory.join("spec.md"))?;
    let epoch = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::cli_source_revision::current_ref(&conn, id.as_str())?
    };
    let denied=context.board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":revision,"title":"Unsupported direct mature Spec regression"}))?).await.err().ok_or("Direct native Spec update bypassed source custody")?;
    assert!(
        denied.message.contains("exact source return action"),
        "{}",
        denied.message
    );
    let no_op=context.board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":revision,"title":context.receipt.subject.proposed_title}))?).await?;
    assert_eq!(no_op.revision, revision);
    assert_eq!(no_op.card.summary.stage, WorkflowBoardStage::Execute);
    let denied=context.board.explore_step(&serde_json::from_value(json!({"cardId":id,"expectedRevision":revision,"answers":[{"decisionId":"reopen-custody-question","action":"edit","answer":"A changed commitment must use explicit source return first"}]}))?).await.err().ok_or("Exploration changed commitment without source custody")?;
    assert!(
        denied.message.contains("exact source return action"),
        "{}",
        denied.message
    );
    assert_eq!(fs::read(directory.join("spec.md"))?, before);
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        repo::cli_source_revision::current_ref(&conn, id.as_str())?,
        epoch
    );
    assert_eq!(
        repo::get_card_detail(&conn, id.as_str())?.card.revision,
        i64::try_from(revision)?
    );
    let decisions:u64=conn.query_row("SELECT count(*) FROM workflow_board_decisions WHERE card_id=?1 AND decision_id='reopen-custody-question'",[id.as_str()],|r|r.get(0))?;
    assert_eq!(decisions, 0);
    Ok(())
}
pub(super) async fn edit_after_reopen(context: &Context, revision: u64) -> TestResult {
    let updated=context.board.update_spec(&serde_json::from_value(json!({"cardId":context.receipt.subject.card_id,"expectedRevision":revision,"title":"Native edit after explicit source reopening"}))?).await?;
    assert_eq!(updated.revision, revision + 1);
    assert_eq!(updated.card.summary.stage, WorkflowBoardStage::Spec);
    assert_ne!(
        updated.spec_digest.as_deref(),
        Some(context.receipt.spec_digest.as_str())
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert!(
        repo::cli_adoption_spec_mapping::require_approved(
            &conn,
            context.receipt.subject.card_id.as_str()
        )
        .is_err()
    );
    Ok(())
}
