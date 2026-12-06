use super::*;
pub(super) async fn prove(
    context: &Context,
    input: &RestoreInput,
    actor: DecisionPrincipal<'_>,
    original: &[u8],
) -> TestResult {
    let before = custody(context)?;
    let path = context.root.join(&input.subject.original_source_spec.path);
    assert!(
        context
            .board
            .accept_cli_original_source_restoration(
                input,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-issued"
                }
            )
            .await
            .is_err()
    );
    let sessions = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        let read = legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("restoration-read-only")
                .with_scopes(["orchestration:read"]),
        )?;
        let revoked = legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("restoration-revoked"),
        )?;
        legion_persistence::auth_mutations::revoke_session(&conn, &revoked.session_id)?;
        [read, revoked]
    };
    for session in &sessions {
        assert!(
            context
                .board
                .accept_cli_original_source_restoration(
                    input,
                    DecisionPrincipal {
                        subject: &session.subject,
                        session: &session.session_id
                    }
                )
                .await
                .is_err()
        );
    }
    let mut stale = input.clone();
    stale.subject.expected_revision -= 1;
    stale.subject.subject_digest =
        repo::cli_original_source_restoration::subject_digest(&stale.subject)?;
    assert!(
        context
            .board
            .accept_cli_original_source_restoration(&stale, actor)
            .await
            .is_err()
    );
    let mut changed = original.to_vec();
    changed.extend_from_slice(b"\nUnreviewed source body drift\n");
    fs::write(&path, changed)?;
    assert!(
        context
            .board
            .accept_cli_original_source_restoration(input, actor)
            .await
            .is_err()
    );
    fs::write(&path, original)?;
    let held = context.root.join("held-original-source.md");
    assert!(!held.exists());
    fs::rename(&path, &held)?;
    assert!(
        context
            .board
            .accept_cli_original_source_restoration(input, actor)
            .await
            .is_err()
    );
    fs::rename(held, &path)?;
    Box::pin(atomic_refusals(context, input, actor)).await?;
    assert_eq!(custody(context)?, before);
    assert_eq!(fs::read(&path)?, original);
    Ok(())
}

#[tokio::test]
async fn copied_checkout_cannot_reuse_original_restoration_consent() -> TestResult {
    let context = context(Case::Plain).await?;
    let actor = DecisionPrincipal {
        subject: &context.subject,
        session: &context.session,
    };
    prepare_reviewed_spec(&context, actor).await?;
    let path = context.root.join(&context.receipt.subject.source_spec_path);
    let original = fs::read_to_string(&path)?.replace(
        &format!("title: {}\n", context.receipt.subject.proposed_title),
        &format!("title: {}\n", context.receipt.subject.original_title),
    );
    fs::write(&path, original)?;
    let query = TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    };
    let input = RestoreInput {
        command_id: "old-checkout-consent".into(),
        subject: context
            .board
            .preview_cli_original_source_restoration(&query)?,
        reason: "Consent was given to the original reviewed checkout".into(),
    };
    let cloned = context.temp.path().join("copied-original-checkout");
    fs::create_dir(&cloned)?;
    for (path, bytes) in source_bytes(&context)? {
        let dest = cloned.join(path);
        fs::create_dir_all(dest.parent().ok_or("parent")?)?;
        fs::write(dest, bytes)?;
    }
    let relative = Path::new(".legion/workflows").join(query.card_id.as_str());
    fs::create_dir_all(cloned.join(&relative))?;
    for name in ["spec.md", "card.json"] {
        fs::copy(
            context.root.join(&relative).join(name),
            cloned.join(&relative).join(name),
        )?;
    }
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![query.project_id.as_str(), cloned.to_string_lossy()],
        )?;
    }
    let fresh = context
        .board
        .preview_cli_original_source_restoration(&query);
    let attempted = context
        .board
        .accept_cli_original_source_restoration(&input, actor)
        .await;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![query.project_id.as_str(), context.root.to_string_lossy()],
        )?;
    }
    assert!(
        fresh.is_err(),
        "A copied checkout offered a new original-root restoration preview"
    );
    assert!(
        attempted.is_err(),
        "A copied checkout accepted consent captured for another reviewed physical root"
    );
    Ok(())
}

async fn atomic_refusals(
    context: &Context,
    input: &RestoreInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let before = custody(context)?;
    let native = context
        .root
        .join(".legion/workflows")
        .join(input.subject.card_id.as_str())
        .join("spec.md");
    let native_bytes = fs::read(&native)?;
    for trigger in [
        "CREATE TRIGGER fail_original_restoration BEFORE INSERT ON workflow_board_cli_origin_restorations BEGIN SELECT RAISE(ABORT,'injected restoration failure'); END;",
        "CREATE TRIGGER revoke_original_restoration AFTER INSERT ON workflow_board_cli_origin_restorations BEGIN UPDATE auth_sessions SET revoked_at=1 WHERE session_id=NEW.actor_session; END;",
    ] {
        {
            let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
            conn.execute_batch(trigger)?;
        }
        assert!(
            context
                .board
                .accept_cli_original_source_restoration(input, actor)
                .await
                .is_err()
        );
        assert_eq!(custody(context)?, before);
        assert_eq!(fs::read(&native)?, native_bytes);
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("DROP TRIGGER IF EXISTS fail_original_restoration; DROP TRIGGER IF EXISTS revoke_original_restoration;")?;
    }
    Ok(())
}
