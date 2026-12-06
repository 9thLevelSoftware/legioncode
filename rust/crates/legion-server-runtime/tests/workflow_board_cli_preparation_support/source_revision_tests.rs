use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReviewDecision as Decision,
    WorkflowBoardReviewCliTitleSourceRevisionInput as Review,
};
#[tokio::test]
async fn reviewed_title_source_requires_fresh_spec_approval_and_keeps_plan_pending() -> TestResult {
    let context = context(Case::Plain).await?;
    if let Some(path) = std::env::var_os("LEGIONCODE_TEST_CLI_SOURCE_REVIEW_CLIENT_MANIFEST") {
        return retain_source_review_seed(context, Path::new(&path));
    }
    let input = Input {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
        reconciliation_command_id: context.receipt.command_id.clone(),
    };
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    prove_rejection(&context, &input, actor).await?;
    let proposal =
        context
            .board
            .propose_cli_title_source_revision(&input, "title-successor-2", actor)?;
    let command = Review {
        command_id: "accept-title-successor".into(),
        proposal,
        decision: Decision::Accept,
        reason: "Reviewed the exact title-only capture; all other source bytes remain original"
            .into(),
    };
    refuse_unqualified_review(&context, &command, actor).await?;
    let result = context
        .board
        .review_cli_title_source_revision(&command, actor)
        .await?;
    assert_eq!(
        context
            .board
            .review_cli_title_source_revision(&command, actor)
            .await?,
        result
    );
    assert!(result.source_revision.is_some());
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::cli_adoption_spec_mapping::require_current(&conn, input.card_id.as_str())?;
        assert!(
            repo::cli_adoption_spec_mapping::require_approved(&conn, input.card_id.as_str())
                .is_err()
        );
        let original =
            repo::get_cli_import_by_card(&conn, input.card_id.as_str())?.ok_or("import")?;
        assert_eq!(
            original.source_digest,
            context.receipt.subject.imported_source_digest
        );
    }
    prove_epoch_freshness(&context, &input, &command, actor).await?;
    let approved=context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":input.card_id,"expectedRevision":context.receipt.revision,"expectedDigest":context.receipt.spec_digest}))?,actor.subject,actor.session).await?;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::cli_adoption_spec_mapping::require_approved(&conn, input.card_id.as_str())?;
        assert!(
            repo::cli_adoption_plan_mapping::require_current(&conn, input.card_id.as_str())
                .is_err()
        );
        assert_eq!(
            approved.card.spec.spec_digest.as_deref(),
            Some(context.receipt.spec_digest.as_str())
        );
    }
    source_review_archive::prove(&context, actor)?;
    refuse_old_mapping_approval(&context, &input, &command)?;
    let history = context.board.cli_title_source_review_history(&TitleQuery {
        project_id: input.project_id,
        card_id: input.card_id,
    })?;
    assert_eq!(history.receipts.len(), 3);
    assert!(!serde_json::to_string(&history)?.contains(&context.session));
    Ok(())
}
async fn prove_epoch_freshness(
    context: &Context,
    input: &Input,
    old: &Review,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let proposal =
        context
            .board
            .propose_cli_title_source_revision(input, "title-successor-3", actor)?;
    let result = context
        .board
        .review_cli_title_source_revision(
            &Review {
                command_id: "accept-second-epoch".into(),
                proposal,
                decision: Decision::Accept,
                reason: "Fresh independent explicit source review at the current card revision"
                    .into(),
            },
            actor,
        )
        .await?;
    assert_ne!(
        result.source_revision,
        context
            .board
            .cli_title_source_review_history(&TitleQuery {
                project_id: input.project_id.clone(),
                card_id: input.card_id.clone()
            })?
            .receipts[1]
            .source_revision
    );
    assert!(
        context
            .board
            .review_cli_title_source_revision(old, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let card = repo::get_card_detail(&conn, input.card_id.as_str())?.card;
    assert_eq!(
        card.spec_digest.as_deref(),
        Some(context.receipt.spec_digest.as_str())
    );
    repo::cli_adoption_spec_mapping::require_current(&conn, input.card_id.as_str())?;
    assert!(
        repo::cli_adoption_spec_mapping::require_approved(&conn, input.card_id.as_str()).is_err()
    );
    Ok(())
}
fn refuse_old_mapping_approval(context: &Context, input: &Input, old: &Review) -> TestResult {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let old =
        repo::cli_adoption_receipts::get(&conn, &format!("source-review:{}", old.command_id))?
            .ok_or("old mapping")?;
    let binding = json!({"receiptId":old.input.receipt_id,"receiptDigest":old.digest,"manifestDigest":old.input.mapping_evidence["manifestDigest"],"pendingPlanManifestDigest":old.input.mapping_evidence["planManifestDigest"]});
    conn.execute("UPDATE workflow_board_approvals SET metadata_json=json_set(metadata_json,'$.cliSpecMapping',json(?2)) WHERE card_id=?1 AND gate='spec' AND status='valid'",rusqlite::params![input.card_id.as_str(),binding.to_string()])?;
    assert!(
        repo::cli_adoption_spec_mapping::require_approved(&conn, input.card_id.as_str()).is_err()
    );
    Ok(())
}

async fn refuse_unqualified_review(
    context: &Context,
    command: &Review,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    assert!(
        context
            .board
            .review_cli_title_source_revision(
                command,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-issued"
                }
            )
            .await
            .is_err()
    );
    let path = context
        .root
        .join(".legion-cli/specs/spec-integrity/SPEC.md");
    let original = fs::read(&path)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\nUnreviewed body amendment\n");
    fs::write(&path, changed)?;
    assert!(
        context
            .board
            .review_cli_title_source_revision(command, actor)
            .await
            .is_err()
    );
    fs::write(&path, original)?;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("CREATE TRIGGER fail_source_review_mapping BEFORE INSERT ON workflow_board_cli_spec_mapping_confirmations BEGIN SELECT RAISE(ABORT,'injected source mapping failure'); END;")?;
    }
    assert!(
        context
            .board
            .review_cli_title_source_revision(command, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        repo::cli_source_revision::current_ref(
            &conn,
            command.proposal.proof.receipt.subject.card_id.as_str()
        )?,
        None
    );
    assert_eq!(
        repo::cli_source_revision::history(
            &conn,
            command.proposal.proof.receipt.subject.card_id.as_str()
        )?
        .receipts
        .len(),
        1
    );
    conn.execute_batch("DROP TRIGGER fail_source_review_mapping;")?;
    Ok(())
}

async fn prove_rejection(
    context: &Context,
    input: &Input,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let proposal =
        context
            .board
            .propose_cli_title_source_revision(input, "title-successor-1", actor)?;
    let rejected = Review {
        command_id: "reject-title-successor".into(),
        proposal,
        decision: Decision::Reject,
        reason: "Review the exact source once more before accepting".into(),
    };
    let rejection = context
        .board
        .review_cli_title_source_revision(&rejected, actor)
        .await?;
    assert_eq!(
        context
            .board
            .review_cli_title_source_revision(&rejected, actor)
            .await?,
        rejection
    );
    let mut reconsider = rejected.clone();
    reconsider.command_id = "cannot-reconsider".into();
    reconsider.decision = Decision::Accept;
    assert!(
        context
            .board
            .review_cli_title_source_revision(&reconsider, actor)
            .await
            .is_err()
    );
    Ok(())
}

fn retain_source_review_seed(context: Context, manifest: &Path) -> TestResult {
    use std::io::Write as _;
    if !manifest.is_absolute() || manifest.exists() {
        return Err("Expected a fresh absolute source-review client manifest".into());
    }
    let card = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        assert_eq!(
            repo::cli_source_revision::history(&conn, context.receipt.subject.card_id.as_str())?
                .receipts,
            []
        );
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_cli_source_revision_proposals",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
        repo::get_card_detail(&conn, context.receipt.subject.card_id.as_str())?.card
    };
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        &mut file,
        &json!({"home":context.temp.path(),"workspace":context.root,"projectId":card.project_id,"cardId":card.card_id,"cardRevision":card.revision,"currentStage":card.stage,"expectedTitle":card.title,"expectedSpecDigest":card.spec_digest,"originalSourceDigest":context.receipt.subject.imported_source_digest,"currentSourceDigest":context.receipt.subject.current_source_digest,"reconciliationCommandId":context.receipt.command_id}),
    )?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    let _ = context.temp.keep();
    eprintln!(
        "CLI_SOURCE_REVIEW_CLIENT_SEED retained accepted title; no proposal or source review; no credential exported"
    );
    Ok(())
}

#[path = "source_revision_plan_tests.rs"]
mod source_revision_plan_tests;

#[path = "source_review_archive.rs"]
mod source_review_archive;

#[tokio::test]
async fn source_body_drift_returns_authenticated_blocked_preview_without_proposal_authority()
-> TestResult {
    let context = context(Case::Body).await?;
    let input = Input {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
        reconciliation_command_id: context.receipt.command_id.clone(),
    };
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    assert!(
        context
            .board
            .propose_cli_title_source_revision(
                &input,
                "blocked-preview",
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-issued"
                }
            )
            .is_err()
    );
    let preview =
        context
            .board
            .propose_cli_title_source_revision(&input, "blocked-preview", actor)?;
    assert_eq!(preview.proof.status, Status::Blocked);
    assert_eq!(preview.proof.authority, Authority::None);
    assert!(
        preview
            .proof
            .blockers
            .iter()
            .any(|blocker| blocker.code == "otherSpecBytesChanged")
    );
    assert!(
        context
            .board
            .review_cli_title_source_revision(
                &Review {
                    command_id: "cannot-accept-blocked-preview".into(),
                    proposal: preview,
                    decision: Decision::Accept,
                    reason: "A blocked preview cannot create source authority".into()
                },
                actor
            )
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    for table in [
        "workflow_board_cli_source_revision_proposals",
        "workflow_board_cli_source_reviews",
        "workflow_board_cli_source_epochs",
    ] {
        let count: u64 =
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(count, 0);
    }
    assert!(!context.root.join(".legion-cli/engine.lock").exists());
    Ok(())
}
