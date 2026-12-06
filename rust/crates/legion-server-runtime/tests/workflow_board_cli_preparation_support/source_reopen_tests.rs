use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReturnReceipt as ReturnReceipt,
    WorkflowBoardCliTitleSourceReviewReceipt as Reviewed,
    WorkflowBoardReturnCliSourceForRevisionInput as ReturnInput,
};
pub(super) async fn prove(
    context: &Context,
    revision: u64,
    reviewed: &Reviewed,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let query = TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    };
    assert!(context.board.return_for_revision(&serde_json::from_value(json!({"cardId":query.card_id,"expectedRevision":revision,"targetStage":"spec","reason":"Generic return must not strand reviewed source"}))?).await.is_err());
    let denied=context.board.propose_amendment(&serde_json::from_value(json!({"cardId":query.card_id,"expectedRevision":revision,"targetStage":"spec","reason":"Generic amendment must not retain reviewed source epoch"}))?,actor.subject).await.err().ok_or("Generic Spec amendment bypassed exact source return")?;
    assert!(
        denied.message.contains("exact source return action"),
        "{}",
        denied.message
    );
    source_reopen_guard_tests::prove(context, revision).await?;
    let subject = context.board.preview_cli_source_return(&query)?;
    assert_eq!(subject.expected_revision, revision);
    let command = ReturnInput {
        command_id: "source-reopen-1".into(),
        subject,
        reason: "Explicitly reopen unchanged reviewed source for a fresh Spec and Plan".into(),
    };
    refuse_unsafe_return(context, &command, actor).await?;
    let returned = context
        .board
        .return_cli_source_for_revision(&command, actor)
        .await?;
    assert_ne!(
        Some(&returned.source_revision),
        reviewed.source_revision.as_ref()
    );
    assert_eq!(returned.spec_digest, context.receipt.spec_digest);
    assert_eq!(
        context
            .board
            .return_cli_source_for_revision(&command, actor)
            .await?,
        returned
    );
    assert_old_approval_cannot_revive(context)?;
    Box::pin(refresh_spec_and_plan(context, &returned, reviewed, actor)).await?;
    assert!(
        context
            .board
            .return_cli_source_for_revision(&command, actor)
            .await
            .is_err()
    );
    let reused_genesis = ReturnInput {
        command_id: reviewed.input.command_id.clone(),
        subject: context.board.preview_cli_source_return(&query)?,
        reason: "A prior review command cannot become a new return epoch".into(),
    };
    assert!(
        context
            .board
            .return_cli_source_for_revision(&reused_genesis, actor)
            .await
            .is_err()
    );
    let next = ReturnInput {
        command_id: "source-reopen-2".into(),
        subject: context.board.preview_cli_source_return(&query)?,
        reason: "A later explicit reopen must use another immutable epoch".into(),
    };
    let next = context
        .board
        .return_cli_source_for_revision(&next, actor)
        .await?;
    assert_ne!(next.source_revision, returned.source_revision);
    assert!(
        context
            .board
            .return_cli_source_for_revision(&command, actor)
            .await
            .is_err()
    );
    assert_custody(context, &query, &next, &returned)?;
    source_return_archive::prove(context, actor)?;
    source_reopen_guard_tests::edit_after_reopen(context, next.revision).await?;
    eprintln!(
        "CLI_REVIEWED_SOURCE_REOPEN nonAbaEpoch=true unchangedSpec=true freshSpecPlanApproved=true rollbackReplay=true noSourceWrites=true"
    );
    Ok(())
}
async fn refuse_unsafe_return(
    context: &Context,
    input: &ReturnInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    assert!(
        context
            .board
            .return_cli_source_for_revision(
                input,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-issued"
                }
            )
            .await
            .is_err()
    );
    let file = context
        .root
        .join(".legion-cli/specs/spec-integrity/SPEC.md");
    let original = fs::read(&file)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\nUnreviewed drift\n");
    fs::write(&file, changed)?;
    assert!(
        context
            .board
            .return_cli_source_for_revision(input, actor)
            .await
            .is_err()
    );
    fs::write(file, original)?;
    refuse_check_fence(context, input, actor).await?;
    refuse_interrupted_action(context, input, actor).await?;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("CREATE TRIGGER fail_source_return BEFORE INSERT ON workflow_board_cli_source_returns BEGIN SELECT RAISE(ABORT,'injected return rollback'); END;")?;
    }
    assert!(
        context
            .board
            .return_cli_source_for_revision(input, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        repo::get_card_detail(&conn, input.subject.card_id.as_str())?
            .card
            .revision,
        i64::try_from(input.subject.expected_revision)?
    );
    assert_eq!(
        repo::cli_source_revision::current_ref(&conn, input.subject.card_id.as_str())?.as_ref(),
        Some(&input.subject.expected_source_epoch)
    );
    let count: u64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_cli_source_returns",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    conn.execute_batch("DROP TRIGGER fail_source_return;")?;
    Ok(())
}
async fn refuse_check_fence(
    context: &Context,
    input: &ReturnInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    use repo::planned_check_claims as claims;
    let claim = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        let card = repo::get_card_detail(&conn, input.subject.card_id.as_str())?.card;
        let root = legion_persistence::worktree_lookup::normalize_project_path_for_comparison(
            context
                .root
                .canonicalize()?
                .to_str()
                .ok_or("root encoding")?,
        );
        let hash = legion_workflows::sha256_prefixed(b"explicit test-owned never spawned claim");
        let subject = claims::Subject {
            project_id: card.project_id,
            card_id: card.card_id,
            check_id: "check".into(),
            receipt_id: "return-fence".into(),
            checkout_digest: legion_workflows::sha256_prefixed(root.as_bytes()),
            card_revision: card.revision,
            plan_approval_id: None,
            plan_digest: card.plan_digest,
            spec_digest: card.spec_digest,
            argv_digest: hash.clone(),
            source_snapshot_digest: hash.clone(),
            source_inputs_digest: hash.clone(),
            runner_digest: hash,
        };
        match claims::claim(
            &conn,
            "return-fence",
            &subject,
            "test-owned-no-process",
            "2026-11-29T00:00:00Z",
        )? {
            claims::Admission::New(claim) => claim,
            claims::Admission::Replay(_) => return Err("unexpected claim replay".into()),
        }
    };
    assert!(
        context
            .board
            .return_cli_source_for_revision(input, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    claims::settle(
        &conn,
        &claim,
        claims::EndState::NeverStarted,
        "Fixture owns this claim and never spawned any subprocess",
        "2026-11-29T00:00:01Z",
    )?;
    Ok(())
}
fn assert_old_approval_cannot_revive(context: &Context) -> TestResult {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let id = context.receipt.subject.card_id.as_str();
    assert!(repo::cli_adoption_spec_mapping::require_current(&conn, id).is_err());
    conn.execute("UPDATE workflow_board_approvals SET status='valid' WHERE card_id=?1 AND gate IN ('spec','plan') AND revision=(SELECT max(a.revision) FROM workflow_board_approvals a WHERE a.card_id=?1 AND a.gate=workflow_board_approvals.gate)",[id])?;
    assert!(repo::cli_adoption_spec_mapping::require_approved(&conn, id).is_err());
    assert!(repo::cli_adoption_plan_mapping::require_approved(&conn, id).is_err());
    conn.execute("UPDATE workflow_board_approvals SET status='stale' WHERE card_id=?1 AND gate IN ('spec','plan')",[id])?;
    Ok(())
}
async fn refresh_spec_and_plan(
    context: &Context,
    returned: &ReturnReceipt,
    reviewed: &Reviewed,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let id = &context.receipt.subject.card_id;
    let review = read_review(context)?;
    let spec = repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "reopened-source-spec".into(),
        card_id: id.to_string(),
        expected_revision: i64::try_from(returned.revision)?,
        expected_spec_digest: returned.spec_digest.clone(),
        expected_manifest_digest: review.spec.manifest_digest.ok_or("Spec manifest")?,
        predecessor_receipt_id: reviewed.mapping_receipt_id.clone(),
    };
    assert!(context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":returned.revision,"expectedDigest":returned.spec_digest}))?,actor.subject,actor.session).await.is_err());
    context.board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved=context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":returned.revision,"expectedDigest":returned.spec_digest}))?,actor.subject,actor.session).await?;
    let review = read_review(context)?;
    assert!(
        context
            .board
            .approve_plan_authenticated(
                &serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision}))?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    let plan = ConfirmPlanMappingInput {
        receipt_id: "reopened-source-plan".into(),
        card_id: id.to_string(),
        expected_revision: i64::try_from(approved.revision)?,
        expected_plan_digest: review.plan.subject_digest.ok_or("Plan digest")?,
        expected_manifest_digest: review.plan.manifest_digest.ok_or("Plan manifest")?,
        predecessor_receipt_id: Some("reviewed-source-plan".into()),
        spec_receipt_id: spec.receipt_id,
    };
    context.board.confirm_cli_plan_mapping(&plan, actor).await?;
    let approved = context
        .board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Execute);
    Ok(())
}

async fn refuse_interrupted_action(
    context: &Context,
    input: &ReturnInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let id = input.subject.card_id.as_str();
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::record_external_action(
            &conn,
            &repo::types_m3::RecordExternalActionInput {
                id: "source-return-interrupted",
                card_id: id,
                action_kind: "external_edit",
                target_id: None,
                stage_run_id: None,
                idempotency_key: "source-return-interrupted",
                status: "interrupted",
                expected_snapshot_digest: None,
                observed_snapshot_digest: None,
                details_json: "{}",
            },
            "2026-11-29T00:00:00Z",
        )?;
    }
    assert!(
        context
            .board
            .return_cli_source_for_revision(input, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    repo::reconcile_interrupted_action(
        &conn,
        &repo::types_m3::ReconcileInterruptedActionInput {
            card_id: id,
            action_id: "source-return-interrupted",
            status: "reconciled",
            observed_snapshot_digest: None,
            note: Some("Test-owned record had no external effect"),
            reconciled_by: actor.subject,
        },
        "2026-11-29T00:00:01Z",
    )?;
    Ok(())
}

pub(super) fn retain_seed(context: Context, path: &Path) -> TestResult {
    use std::io::Write as _;
    if !path.is_absolute() || path.exists() {
        return Err("Expected a fresh absolute source-return client manifest".into());
    }
    let query = TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    };
    let preview = context.board.preview_cli_source_return(&query)?;
    assert_eq!(
        context.board.cli_source_return_history(&query)?.receipts,
        []
    );
    let card = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::get_card_detail(&conn, query.card_id.as_str())?.card
    };
    assert_eq!(card.stage, "execute");
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    serde_json::to_writer_pretty(
        &mut file,
        &json!({"home":context.temp.path(),"workspace":context.root,"projectId":card.project_id,"cardId":card.card_id,"cardRevision":card.revision,"currentStage":card.stage,"expectedTitle":card.title,"expectedSpecDigest":card.spec_digest,"expectedPlanDigest":card.plan_digest,"sourceEpoch":preview.expected_source_epoch,"sourceReturnPreview":preview,"reconciliationCommandId":context.receipt.command_id}),
    )?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    let _ = context.temp.keep();
    eprintln!(
        "CLI_SOURCE_RETURN_CLIENT_SEED authentic approved Plan retained; zero returns; no credential exported"
    );
    Ok(())
}

#[path = "source_reopen_guard_tests.rs"]
mod source_reopen_guard_tests;

fn assert_custody(
    context: &Context,
    query: &TitleQuery,
    next: &ReturnReceipt,
    returned: &ReturnReceipt,
) -> TestResult {
    let history = context.board.cli_source_return_history(query)?;
    assert_eq!(history.receipts.len(), 2);
    assert!(!serde_json::to_string(&history)?.contains(&context.session));
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        assert_eq!(
            repo::cli_source_revision::current_ref(&conn, query.card_id.as_str())?,
            Some(next.source_revision.clone())
        );
        let count: u64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_cli_source_returns",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 2);
        conn.execute(
            "UPDATE workflow_board_cli_source_epochs SET return_command_id=?2 WHERE card_id=?1",
            rusqlite::params![query.card_id.as_str(), returned.input.command_id],
        )?;
        assert!(repo::cli_source_revision::current_ref(&conn, query.card_id.as_str()).is_err());
        conn.execute(
            "UPDATE workflow_board_cli_source_epochs SET return_command_id=NULL WHERE card_id=?1",
            [query.card_id.as_str()],
        )?;
        assert!(repo::cli_source_revision::current_ref(&conn, query.card_id.as_str()).is_err());
        conn.execute(
            "UPDATE workflow_board_cli_source_epochs SET return_command_id=?2 WHERE card_id=?1",
            rusqlite::params![query.card_id.as_str(), next.input.command_id],
        )?;
    }
    Ok(())
}

#[path = "source_return_archive.rs"]
mod source_return_archive;
