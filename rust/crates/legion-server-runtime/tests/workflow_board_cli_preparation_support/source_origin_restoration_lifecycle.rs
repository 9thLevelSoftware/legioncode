use super::*;
pub(super) async fn prove(
    context: &Context,
    restored: &Restored,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let id = &restored.input.subject.card_id;
    let detail = context.board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":restored.input.subject.project_id}),
    )?)?;
    assert_eq!(detail.summary.stage, WorkflowBoardStage::Spec);
    assert_eq!(detail.summary.title, restored.input.subject.original_title);
    assert_new_basis(context, restored)?;
    assert!(context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":restored.revision,"expectedDigest":restored.spec_digest}))?,actor.subject,actor.session).await.is_err());
    let review = read_review(context)?;
    let spec = repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "restored-original-spec".into(),
        card_id: id.to_string(),
        expected_revision: i64::try_from(restored.revision)?,
        expected_spec_digest: restored.spec_digest.clone(),
        expected_manifest_digest: review.spec.manifest_digest.ok_or("Spec manifest")?,
        predecessor_receipt_id: Some("source-review:plan-source-review".into()),
    };
    context.board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved=context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":restored.revision,"expectedDigest":restored.spec_digest}))?,actor.subject,actor.session).await?;
    let authored = Box::pin(author_plan(context, approved.revision, &spec.receipt_id)).await?;
    let review = read_review(context)?;
    context
        .board
        .confirm_cli_plan_mapping(
            &ConfirmPlanMappingInput {
                receipt_id: "restored-original-plan".into(),
                card_id: id.to_string(),
                expected_revision: i64::try_from(authored.revision)?,
                expected_plan_digest: authored.plan_digest.ok_or("Plan digest")?,
                expected_manifest_digest: review.plan.manifest_digest.ok_or("Plan manifest")?,
                predecessor_receipt_id: None,
                spec_receipt_id: spec.receipt_id,
            },
            actor,
        )
        .await?;
    let plan = context
        .board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":id,"expectedRevision":authored.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(plan.card.summary.stage, WorkflowBoardStage::Execute);
    let query = TitleQuery {
        project_id: restored.input.subject.project_id.clone(),
        card_id: id.clone(),
    };
    let next=context.board.return_cli_source_for_revision(&serde_json::from_value(json!({"commandId":"restored-original-normal-return","subject":context.board.preview_cli_source_return(&query)?,"reason":"Return the restored original basis with another fresh custody epoch"}))?,actor).await?;
    assert_eq!(next.spec_digest, restored.spec_digest);
    assert_eq!(
        next.source_revision.source_digest,
        restored.source_revision.source_digest
    );
    assert_ne!(next.source_revision, restored.source_revision);
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        assert_eq!(
            repo::cli_source_revision::current_ref(&conn, id.as_str())?,
            Some(next.source_revision)
        );
        assert!(repo::cli_adoption_spec_mapping::require_approved(&conn, id.as_str()).is_err());
    }
    assert!(
        context
            .board
            .accept_cli_original_source_restoration(&restored.input, actor)
            .await
            .is_err()
    );
    let history = context
        .board
        .cli_original_source_restoration_history(&query)?;
    assert_eq!(history.receipts, vec![restored.clone()]);
    assert!(!serde_json::to_string(&history)?.contains(&context.session));
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let starts:u64=conn.query_row("SELECT count(*) FROM orchestration_v2_effect_outbox WHERE effect_type IN('provider-turn.start','provider-turn.restart')",[],|r|r.get(0))?;
    assert_eq!(starts, 0);
    Ok(())
}

fn assert_new_basis(context: &Context, restored: &Restored) -> TestResult {
    let id = &restored.input.subject.card_id;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        assert_eq!(
            repo::cli_source_revision::current_ref(&conn, id.as_str())?,
            Some(restored.source_revision.clone())
        );
        assert_eq!(
            repo::cli_source_revision::effective_source_digest(
                &conn,
                id.as_str(),
                &context.receipt.subject.imported_source_digest
            )?,
            context.receipt.subject.imported_source_digest
        );
        assert!(repo::cli_adoption_spec_mapping::require_current(&conn, id.as_str()).is_err());
        assert!(repo::cli_adoption_spec_mapping::require_approved(&conn, id.as_str()).is_err());
    }
    Ok(())
}
