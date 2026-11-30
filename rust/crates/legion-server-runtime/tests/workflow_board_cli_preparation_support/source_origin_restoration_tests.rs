use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliOriginalSourceRestorationInput as RestoreInput,
    WorkflowBoardCliOriginalSourceRestorationReceipt as Restored,
    WorkflowBoardCliOriginalSourceRestorationSubject as RestoreSubject,
};
#[path = "source_origin_restoration_guards.rs"]
mod guards;
#[path = "source_origin_restoration_lifecycle.rs"]
mod lifecycle;
#[path = "source_origin_restoration_recovery.rs"]
mod recovery;

#[tokio::test]
async fn byte_exact_original_source_restoration_has_a_native_recovery_path() -> TestResult {
    Box::pin(prove()).await
}

async fn prove() -> TestResult {
    let context = context(Case::Plain).await?;
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    let (reviewed, revision) = prepare_reviewed_spec(&context, actor).await?;
    let query = TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    };
    let path = context.root.join(&context.receipt.subject.source_spec_path);
    let original_bytes = restore_original_bytes(&context, &reviewed)?;
    let before = custody(&context)?;
    let native_spec = context
        .root
        .join(".legion/workflows")
        .join(query.card_id.as_str())
        .join("spec.md");
    let native_bytes = fs::read(&native_spec)?;
    let scanned = context.board.preview_cli_import(&serde_json::from_value(json!({
        "projectId":query.project_id,"specId":context.receipt.subject.source_spec_id,"cliDir":".legion-cli"
    }))?)?;
    assert_eq!(
        scanned.source_digest,
        context.receipt.subject.imported_source_digest
    );
    assert!(
        context
            .board
            .preview_cli_title_reconciliation(&query)
            .is_err()
    );
    let refused = context.board.return_for_revision(&serde_json::from_value(json!({
        "cardId":query.card_id,"expectedRevision":revision,"targetStage":"spec","reason":"Inspect byte-exact original source restoration"
    }))?).await.err().ok_or("Generic return unexpectedly bypassed custody")?;
    assert!(
        refused.message.contains("exact source return action"),
        "{}",
        refused.message
    );
    let refused = context.board.update_spec(&serde_json::from_value(json!({
        "cardId":query.card_id,"expectedRevision":revision,"title":context.receipt.subject.original_title
    }))?).await.err().ok_or("Direct edit unexpectedly bypassed custody")?;
    assert!(
        refused.message.contains("exact source return action"),
        "{}",
        refused.message
    );
    assert_eq!(custody(&context)?, before);
    assert_eq!(fs::read(&native_spec)?, native_bytes);
    assert_eq!(fs::read(&path)?, original_bytes);
    let subject = context
        .board
        .preview_cli_original_source_restoration(&query)
        .expect(
            "Byte-exact immutable original source requires an explicit native restoration review",
        );
    let input = RestoreInput {
        command_id: "restore-original-source".into(),
        subject,
        reason:
            "Reviewed exact original CLI bytes and restore only the native title with new custody"
                .into(),
    };
    Box::pin(guards::prove(&context, &input, actor, &original_bytes)).await?;
    if let Some(path) =
        std::env::var_os("LEGION_REALIGNMENT_ORIGINAL_SOURCE_RESTORATION_CLIENT_SEED")
    {
        return retain_seed(context, &input.subject, Path::new(&path));
    }
    let restored = context
        .board
        .accept_cli_original_source_restoration(&input, actor)
        .await?;
    assert_eq!(
        context
            .board
            .accept_cli_original_source_restoration(&input, actor)
            .await?,
        restored
    );
    assert_eq!(restored.revision, revision + 1);
    assert_ne!(restored.spec_digest, context.receipt.spec_digest);
    assert_eq!(
        restored.input.subject.original_native_spec_digest,
        context.receipt.subject.expected_spec_digest
    );
    assert_eq!(fs::read(&path)?, original_bytes);
    Box::pin(lifecycle::prove(&context, &restored, actor)).await?;
    recovery::cold_reopen(context, &restored)?;
    Ok(())
}

fn custody(context: &Context) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let card = &context.receipt.subject.card_id;
    let raw: String = conn.query_row("SELECT json_object('revision',c.revision,'stage',c.stage,'title',c.title,'specDigest',c.spec_digest,'validApprovals',(SELECT count(*) FROM workflow_board_approvals a WHERE a.card_id=c.card_id AND a.status='valid'),'providerStarts',(SELECT count(*) FROM orchestration_v2_effect_outbox WHERE effect_type IN('provider-turn.start','provider-turn.restart')),'sourceReturns',(SELECT count(*) FROM workflow_board_cli_source_returns WHERE card_id=c.card_id)) FROM workflow_board_cards c WHERE card_id=?1", [card.as_str()], |row|row.get(0))?;
    let mut value: serde_json::Value = serde_json::from_str(&raw)?;
    value["epoch"] = serde_json::to_value(repo::cli_source_revision::current_ref(
        &conn,
        card.as_str(),
    )?)?;
    Ok(value)
}

fn retain_seed(context: Context, subject: &RestoreSubject, path: &Path) -> TestResult {
    use std::io::Write as _;
    if !path.is_absolute() || path.exists() {
        return Err("Expected fresh absolute restoration seed manifest".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer_pretty(
        &mut file,
        &json!({"home":context.temp.path(),"workspace":context.root,"projectId":subject.project_id,"cardId":subject.card_id,"expectedRevision":subject.expected_revision,"expectedPriorTitle":subject.current_native_title,"expectedNextTitle":subject.original_title,"expectedOriginalSourceDigest":subject.original_capture.source_digest,"originalNativeSpecDigest":subject.original_native_spec_digest,"expectedNativeSpecDigest":subject.expected_spec_digest,"genesisReviewCommandId":subject.genesis_review_command_id}),
    )?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    let _ = context.temp.keep();
    Ok(())
}

fn restore_original_bytes(
    context: &Context,
    reviewed: &legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let path = context.root.join(&context.receipt.subject.source_spec_path);
    let reviewed_bytes = fs::read_to_string(&path)?;
    let original = reviewed_bytes
        .replace(
            &format!("title: {}\n", context.receipt.subject.proposed_title),
            &format!("title: {}\n", context.receipt.subject.original_title),
        )
        .into_bytes();
    assert_ne!(original, reviewed_bytes.as_bytes());
    assert_eq!(
        legion_workflows::sha256_prefixed(&original),
        reviewed.input.proposal.proof.original_spec_digest
    );
    fs::write(path, &original)?;
    Ok(original)
}
