use super::*;

#[tokio::test]
async fn native_release_check_requires_human_predicate_and_exact_receipt_observation() -> TestResult
{
    let fixture = fixture()?;
    let input = fixture.candidate(
        vec!["node".into(), "release-probe.mjs".into()],
        Some("release check ok\n"),
    )?;
    assert!(
        fixture
            .board
            .run_release_native_check("local", "local", &input)
            .await
            .is_err()
    );
    let receipt = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(receipt.phase, ProductReleaseNativeCheckPhase::Completed);
    assert_eq!(
        receipt.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    assert_eq!(
        receipt.source_digest_after.as_ref(),
        Some(&receipt.source_digest)
    );
    assert_eq!(
        receipt.runner_digest_after.as_ref(),
        Some(&receipt.runner_digest)
    );
    let replay = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(receipt, replay);
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/release-probe-count"))?,
        "1"
    );
    let snapshot = fixture.board.get_release(&input.project_id)?;
    assert_eq!(
        snapshot.current_candidate.ok_or("candidate")?.observations,
        []
    );
    for (id, result) in [
        (None, "passed"),
        (Some("invented"), "passed"),
        (Some(receipt.receipt_id.as_str()), "failed"),
    ] {
        assert!(
            fixture
                .board
                .apply_release_command(
                    &fixture.human.subject,
                    &fixture.human.session_id,
                    &fixture.observation(&input, id, result)?
                )
                .is_err()
        );
    }
    let observed = fixture.board.apply_release_command(
        &fixture.human.subject,
        &fixture.human.session_id,
        &fixture.observation(&input, Some(&receipt.receipt_id), "passed")?,
    )?;
    assert_eq!(
        observed
            .current_candidate
            .ok_or("candidate")?
            .observations
            .len(),
        1
    );
    latest_failed_receipt_suppresses_prior_pass(&fixture, &input, &receipt, observed.revision)
        .await?;
    reject_mismatched_stdout_and_hidden_dirty_source(&fixture).await?;
    Ok(())
}

#[tokio::test]
async fn native_check_preserves_typed_access_validation_before_execution() -> TestResult {
    let fixture = fixture()?;
    let setup = json!({"capability":"Local fixture","environment":"Fixture","owner":"Reviewer","setupAction":"Prepare fixture","validationProcedure":"Observe fixture access","expectedObservation":"Fixture reachable"});
    let mut input = fixture.candidate_with_access(
        vec!["node".into(), "release-probe.mjs".into()],
        Some("release check ok\n"),
        Some(setup),
    )?;
    assert!(
        fixture
            .board
            .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
            .await
            .is_err()
    );
    let mut action = fixture.observation(&input, None, "passed")?;
    if let legion_contracts::workflow_board::release::ProductReleaseAction::RecordObservation {
        observation,
        ..
    } = &mut action.action
    {
        observation.kind=legion_contracts::workflow_board::release::ProductReleaseObservationKind::AccessValidation;
        observation.procedure = "Observe fixture access".into();
    }
    let validated = fixture.board.apply_release_command(
        &fixture.human.subject,
        &fixture.human.session_id,
        &action,
    )?;
    input.expected_revision = validated.revision;
    let receipt = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(
        receipt.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    Ok(())
}

#[tokio::test]
async fn settled_revoked_run_can_retry_but_unobserved_claim_keeps_checkout_fence() -> TestResult {
    let fixture = fixture()?;
    let card = Box::pin(ordinary_check_card(&fixture, None)).await?;
    let other = fixture.tmp.path().join("other-checkout");
    git(
        &fixture.root,
        &[
            "worktree",
            "add",
            "--detach",
            other.to_str().ok_or("other path")?,
        ],
    )?;
    let separate = Box::pin(ordinary_check_card(
        &fixture,
        Some(
            legion_contracts::orchestration::WorkspaceStrategy::ExistingWorktree {
                worktree_path: other.to_string_lossy().into_owned(),
                branch: None,
            },
        ),
    ))
    .await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let input = fixture.candidate(
        vec![
            "node".into(),
            "release-probe.mjs".into(),
            "--handshake".into(),
            listener.local_addr()?.port().to_string(),
        ],
        Some("release check ok\n"),
    )?;
    let settled = revoke_during_check(&fixture, &input, &listener).await?;

    assert_eq!(settled.phase, ProductReleaseNativeCheckPhase::Settled);
    assert_eq!(settled.result, None);
    assert_reopened_phase(&fixture, &input, ProductReleaseNativeCheckPhase::Settled)?;
    fixture
        .board
        .run_planned_check(card.as_str(), "CHK-OTHER", None)
        .await?;
    let fresh = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("reconciled-owner"),
        )?
    };
    let mut retry = input.clone();
    retry.command_id = "explicit-new-signed-run".into();
    let verified = explicitly_retry(&fixture, &fresh, &retry, &listener).await?;
    let (unknown_input, unknown) = commit_unobserved_claim(&fixture, &fresh, &retry, verified)?;
    assert_reopened_phase(&fixture, &input, ProductReleaseNativeCheckPhase::Claimed)?;
    let replay = fixture
        .board
        .run_release_native_check(&fresh.subject, &fresh.session_id, &unknown_input)
        .await?;
    assert_eq!(replay, unknown);
    let mut unsafe_retry = retry;
    unsafe_retry.command_id = "unsupported-blind-retry".into();
    assert!(
        fixture
            .board
            .run_release_native_check(&fresh.subject, &fresh.session_id, &unsafe_retry)
            .await
            .is_err()
    );
    assert_old_claim_survives_supersession(&fixture, &fresh, &unknown_input).await?;
    let blocked = fixture
        .board
        .run_planned_check(card.as_str(), "CHK-OTHER", None)
        .await
        .expect_err("unresolved physical checkout remains owned");
    assert!(blocked.message.contains("checkout"));
    fixture
        .board
        .run_planned_check(separate.as_str(), "CHK-OTHER", None)
        .await?;
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/release-probe-count"))?,
        "2"
    );
    Ok(())
}
