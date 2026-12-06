use super::*;
#[tokio::test]
async fn original_restoration_before_spec_reapproval_keeps_history_when_root_is_unavailable()
-> TestResult {
    Box::pin(prove_early_restoration()).await
}

async fn prove_early_restoration() -> TestResult {
    let context = context(Case::Plain).await?;
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    let query = TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    };
    let proposal = context.board.propose_cli_title_source_revision(
        &Input {
            project_id: query.project_id.clone(),
            card_id: query.card_id.clone(),
            reconciliation_command_id: context.receipt.command_id.clone(),
        },
        "early-original-source",
        actor,
    )?;
    let reviewed = context
        .board
        .review_cli_title_source_revision(
            &Review {
                command_id: "early-original-review".into(),
                proposal,
                decision: Decision::Accept,
                reason: "Review exact title source before any native reapproval".into(),
            },
            actor,
        )
        .await?;
    restore_original_bytes(&context, &reviewed)?;
    let subject = context
        .board
        .preview_cli_original_source_restoration(&query)?;
    assert_eq!(subject.expected_revision, context.receipt.revision);
    let restored = context
        .board
        .accept_cli_original_source_restoration(
            &RestoreInput {
                command_id: "early-original-restoration".into(),
                subject,
                reason:
                    "Return to exact original source while native Spec is still awaiting review"
                        .into(),
            },
            actor,
        )
        .await?;
    let detail = context.board.get_card_detail(&serde_json::from_value(
        json!({"cardId":query.card_id,"projectId":query.project_id}),
    )?)?;
    assert_eq!(detail.summary.stage, WorkflowBoardStage::Spec);
    let moved = context
        .temp
        .path()
        .join("temporarily-missing-original-root");
    assert!(!moved.exists());
    fs::rename(&context.root, &moved)?;
    assert_eq!(
        context
            .board
            .cli_original_source_restoration_history(&query)?
            .receipts,
        vec![restored]
    );
    assert!(
        context
            .board
            .preview_cli_original_source_restoration(&query)
            .is_err()
    );
    fs::rename(moved, &context.root)?;
    Ok(())
}
pub(super) fn cold_reopen(context: Context, restored: &Restored) -> TestResult {
    let (expected, db_path) = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        let reference =
            repo::cli_source_revision::current_ref(&conn, restored.input.subject.card_id.as_str())?;
        let path: String = conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name='main'",
            [],
            |row| row.get(0),
        )?;
        (reference, path)
    };
    let Context {
        temp: _temp,
        orchestrator,
        board,
        ..
    } = context;
    drop(board);
    drop(orchestrator);
    let reopened = legion_persistence::SqliteStore::open(db_path)?;
    let conn = reopened.connection();
    let query = TitleQuery {
        project_id: restored.input.subject.project_id.clone(),
        card_id: restored.input.subject.card_id.clone(),
    };
    assert_eq!(
        repo::cli_original_source_restoration::history(conn, query.card_id.as_str())?.receipts,
        vec![restored.clone()]
    );
    assert_eq!(
        repo::cli_source_revision::current_ref(conn, query.card_id.as_str())?,
        expected
    );
    assert_eq!(
        repo::cli_source_revision::effective_source_digest(
            conn,
            query.card_id.as_str(),
            &restored.input.subject.original_capture.source_digest
        )?,
        restored.input.subject.original_capture.source_digest
    );
    Ok(())
}
