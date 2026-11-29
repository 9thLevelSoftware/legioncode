use super::*;
use legion_contracts::workflow_board::{WorkflowBoardCliAdoptionReview, WorkflowBoardStage};
use repo::cli_adoption_plan_mapping::ConfirmPlanMappingInput;
#[tokio::test]
async fn reviewed_title_source_explicit_plan_confirmation_and_approval_keep_exact_source_epoch()
-> TestResult {
    let context = context(Case::Plain).await?;
    let id = &context.receipt.subject.card_id;
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    let source_before = source_bytes(&context)?;
    let (reviewed, spec_revision) = prepare_reviewed_spec(&context, actor).await?;
    let authored = author_plan(
        &context,
        spec_revision,
        reviewed
            .mapping_receipt_id
            .as_deref()
            .ok_or("review mapping")?,
    )
    .await?;
    let review = read_review(&context)?;
    let confirm = ConfirmPlanMappingInput {
        receipt_id: "reviewed-source-plan".into(),
        card_id: id.to_string(),
        expected_revision: i64::try_from(authored.revision)?,
        expected_plan_digest: authored.plan_digest.ok_or("Plan digest")?,
        expected_manifest_digest: review.plan.manifest_digest.ok_or("Plan manifest")?,
        predecessor_receipt_id: None,
        spec_receipt_id: reviewed
            .mapping_receipt_id
            .clone()
            .ok_or("review mapping")?,
    };
    let mut stale = confirm.clone();
    stale.receipt_id = "old-source-plan-refused".into();
    stale.spec_receipt_id = "title-source-spec".into();
    assert!(
        context
            .board
            .confirm_cli_plan_mapping(&stale, actor)
            .await
            .is_err()
    );
    assert!(
        context
            .board
            .approve_plan_authenticated(
                &serde_json::from_value(json!({"cardId":id,"expectedRevision":authored.revision}))?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    let mapping = context
        .board
        .confirm_cli_plan_mapping(&confirm, actor)
        .await?;
    assert_eq!(
        mapping.input.spec_receipt_id.as_deref(),
        Some(confirm.spec_receipt_id.as_str())
    );
    let approved = context
        .board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":id,"expectedRevision":authored.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Execute);
    assert_approved_ancestry(&context, &mapping, &reviewed)?;
    if let Some(path) = std::env::var_os("LEGIONCODE_TEST_CLI_SOURCE_RETURN_CLIENT_MANIFEST") {
        return source_reopen_tests::retain_seed(context, Path::new(&path));
    }
    Box::pin(source_reopen_tests::prove(
        &context,
        approved.revision,
        &reviewed,
        actor,
    ))
    .await?;
    assert_eq!(source_bytes(&context)?, source_before);
    eprintln!(
        "CLI_TITLE_SOURCE_PLAN explicitPlanConfirmation=true separateHumanApproval=true oldSpecMappingRefused=true currentEpochExact=true sourceBytesUnchanged=true"
    );
    Ok(())
}
fn read_review(
    context: &Context,
) -> Result<WorkflowBoardCliAdoptionReview, Box<dyn std::error::Error>> {
    context.board.get_card_detail(&serde_json::from_value(json!({"cardId":context.receipt.subject.card_id,"projectId":context.receipt.subject.project_id}))?)?.cli_adoption_review.ok_or_else(||"review".into())
}
async fn author_plan(
    context: &Context,
    revision: u64,
    spec_receipt: &str,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    Box<dyn std::error::Error>,
> {
    let review = read_review(context)?;
    assert_eq!(
        review.plan.approved_spec_receipt_id.as_deref(),
        Some(spec_receipt)
    );
    let suggested = review.suggested_plan.ok_or("source-only Plan suggestion")?;
    let mut input = plan_mapping::plan(context.receipt.subject.card_id.as_str(), revision)?;
    input.strategy = suggested.strategy;
    input.strategy_rationale = suggested.strategy_rationale;
    input.strategy_metadata = suggested.strategy_metadata;
    input.granularity = suggested.granularity;
    input.tasks = Some(suggested.tasks);
    input.checks = Some(suggested.checks);
    input.ac_mappings = Some(suggested.ac_mappings);
    input.preparation_artifacts = suggested.preparation_artifacts;
    Ok(Box::pin(context.board.update_plan(&input)).await?)
}
fn source_bytes(
    context: &Context,
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, Box<dyn std::error::Error>> {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let import = repo::get_cli_import_by_card(&conn, context.receipt.subject.card_id.as_str())?
        .ok_or("import")?;
    let provenance: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
        serde_json::from_str(&import.import_provenance_json)?;
    provenance
        .source_input_manifest
        .ok_or("capture")?
        .files
        .into_iter()
        .map(|file| Ok((file.path.clone(), fs::read(context.root.join(file.path))?)))
        .collect()
}

fn assert_approved_ancestry(
    context: &Context,
    mapping: &repo::cli_adoption_receipts::Receipt,
    reviewed: &legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt,
) -> TestResult {
    let id = &context.receipt.subject.card_id;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::cli_adoption_spec_mapping::require_approved(&conn, id.as_str())?;
        let plan = repo::cli_adoption_plan_mapping::require_approved(&conn, id.as_str())?
            .ok_or("approved mapping")?;
        assert_eq!(plan.digest, mapping.digest);
        assert_eq!(
            repo::cli_source_revision::current_ref(&conn, id.as_str())?,
            reviewed.source_revision
        );
        repo::product_governance::validate_current_plan_product_governance(&conn, id.as_str())?;
    }
    Ok(())
}

#[path = "source_reopen_tests.rs"]
mod source_reopen_tests;

async fn prepare_reviewed_spec(
    context: &Context,
    actor: DecisionPrincipal<'_>,
) -> Result<
    (
        legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt,
        u64,
    ),
    Box<dyn std::error::Error>,
> {
    let id = &context.receipt.subject.card_id;
    let proposal = context.board.propose_cli_title_source_revision(
        &Input {
            project_id: context.receipt.subject.project_id.clone(),
            card_id: id.clone(),
            reconciliation_command_id: context.receipt.command_id.clone(),
        },
        "plan-continuation-source",
        actor,
    )?;
    let reviewed = context
        .board
        .review_cli_title_source_revision(
            &Review {
                command_id: "plan-source-review".into(),
                proposal,
                decision: Decision::Accept,
                reason: "Explicit title-only source review before separately authored Plan".into(),
            },
            actor,
        )
        .await?;
    let spec=context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":context.receipt.revision,"expectedDigest":context.receipt.spec_digest}))?,actor.subject,actor.session).await?;
    Ok((reviewed, spec.revision))
}

#[path = "source_origin_restoration_tests.rs"]
mod source_origin_restoration_tests;
