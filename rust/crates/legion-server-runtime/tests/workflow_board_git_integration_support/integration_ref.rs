use super::{PROJECT, TestResult, acceptance_support, baseline, git, setup_m2_board};
use legion_contracts::workflow_board::{
    ProductAdvanceIntegrationRefInput, ProductIntegrationRefObservation as Observation,
    ProductIntegrationRefPhase, ProductIntegrationRefPreviewInput,
    ProductIntegrationRefReconcileInput, ProductIntegrationRefRecoveryInput,
    release::{ProductReleaseCommandInput, RunReleaseNativeCheckInput},
};
use legion_persistence::auth_mutations::{
    IssueSessionInput, IssuedSession, issue_scoped_session, revoke_session,
};
use legion_persistence::product_release_repo::integration_ref_journal;
use serde_json::{Value, json};

struct Fixture {
    _temp: tempfile::TempDir,
    orch: std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: legion_server_runtime::ProjectWorkflowBoardService,
    root: String,
    actor: IssuedSession,
    candidate: String,
    anchor: String,
}
#[tokio::test]
async fn native_integration_ref_advances_only_exact_human_subject_and_preserves_user_git_state()
-> TestResult {
    let f = Box::pin(ready()).await?;
    let preview = f
        .board
        .preview_integration_ref(&serde_json::from_value(
            json!({"projectId":PROJECT,"candidateId":f.candidate}),
        )?)
        .await?;
    assert!(preview.can_advance);
    assert!(preview.subject.expected_old_commit.is_none());
    assert!(
        preview
            .subject
            .target_ref
            .starts_with("refs/legioncode/integration/")
    );
    let input = ProductAdvanceIntegrationRefInput {
        project_id: legion_contracts::ids::ProjectId::new(PROJECT)?,
        command_id: "advance-exact".into(),
        subject: preview.subject,
    };
    let before = [
        git(&f.root, &["rev-parse", "HEAD"])?,
        git(&f.root, &["symbolic-ref", "HEAD"])?,
        git(
            &f.root,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads/",
            ],
        )?,
        git(&f.root, &["status", "--porcelain"])?,
    ];
    Box::pin(refuse_untrusted(&f, &input)).await?;
    let mut wrong = input.clone();
    wrong.command_id = "wrong-target".into();
    wrong.subject.target_ref = "refs/heads/main".into();
    assert!(
        f.board
            .advance_integration_ref(&wrong, &f.actor.subject, &f.actor.session_id)
            .await
            .is_err()
    );
    let receipt = f
        .board
        .advance_integration_ref(&input, &f.actor.subject, &f.actor.session_id)
        .await?;
    assert_eq!(receipt.phase, ProductIntegrationRefPhase::Advanced);
    assert_eq!(receipt.observed_commit.as_deref(), Some(f.anchor.as_str()));
    assert_eq!(
        git(&f.root, &["rev-parse", &input.subject.target_ref])?,
        f.anchor
    );
    assert_eq!(
        f.board
            .advance_integration_ref(&input, &f.actor.subject, &f.actor.session_id)
            .await?,
        receipt
    );
    let after = [
        git(&f.root, &["rev-parse", "HEAD"])?,
        git(&f.root, &["symbolic-ref", "HEAD"])?,
        git(
            &f.root,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads/",
            ],
        )?,
        git(&f.root, &["status", "--porcelain"])?,
    ];
    assert_eq!(before, after);
    let fresh = f
        .board
        .preview_integration_ref(&serde_json::from_value(
            json!({"projectId":PROJECT,"candidateId":f.candidate}),
        )?)
        .await?;
    assert!(!fresh.can_advance);
    assert_eq!(fresh.latest_receipt, Some(receipt));
    let conn = f.orch.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM product_integration_ref_journal",
            [],
            |r| r.get::<_, u64>(0)
        )?,
        1
    );
    Ok(())
}

#[tokio::test]
async fn recovery_observes_original_local_ref_after_candidate_is_superseded() -> TestResult {
    let f = Box::pin(ready()).await?;
    let project_id = legion_contracts::ids::ProjectId::new(PROJECT)?;
    let inspection = ProductIntegrationRefPreviewInput {
        project_id: project_id.clone(),
        candidate_id: f.candidate.clone(),
    };
    let preview = f.board.preview_integration_ref(&inspection).await?;
    let original = {
        let conn = f.orch.sink().db().lock().map_err(|_| "db")?;
        let root = std::path::Path::new(&f.root).canonicalize()?;
        let admission = integration_ref_journal::begin_at(
            &conn,
            &ProductAdvanceIntegrationRefInput {
                project_id: project_id.clone(),
                command_id: "lost-receipt".into(),
                subject: preview.subject,
            },
            &f.actor.subject,
            &f.actor.session_id,
            &root,
            i64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_millis(),
            )?,
            "2026-11-29T04:30:00Z",
        );
        match admission? {
            integration_ref_journal::Admission::New(claim) => claim.receipt().clone(),
            integration_ref_journal::Admission::Replay(_) => {
                return Err("expected fresh claim".into());
            }
        }
    };
    supersede_candidate(&f, &project_id)?;
    assert!(f.board.preview_integration_ref(&inspection).await.is_err());
    let recovery = ProductIntegrationRefRecoveryInput {
        project_id: project_id.clone(),
    };
    assert_eq!(
        f.board.integration_ref_recovery(&recovery)?.unresolved,
        vec![original.clone()]
    );
    let input = ProductIntegrationRefReconcileInput {
        project_id,
        claim_id: original.claim_id.clone(),
        expected_receipt_digest: original.receipt_digest.clone(),
    };
    let reconcile = || {
        f.board
            .reconcile_integration_ref(&input, &f.actor.subject, &f.actor.session_id)
    };
    let missing = reconcile().await?;
    assert_eq!(missing.observation, Observation::Missing);
    assert_eq!(missing.receipt, original);
    let old = git(&f.root, &["rev-parse", "HEAD^"])?;
    let target = &original.subject.target_ref;
    git(&f.root, &["update-ref", target, &old])?;
    let different = reconcile().await?;
    assert_eq!(different.observation, Observation::Different);
    assert_eq!(different.observed_commit.as_deref(), Some(old.as_str()));
    assert_eq!(different.receipt, original);
    assert_eq!(git(&f.root, &["rev-parse", target])?, old);

    git(&f.root, &["update-ref", target, &f.anchor, &old])?;
    let settled = reconcile().await?;
    assert_eq!(settled.observation, Observation::Desired);
    assert_eq!(settled.observed_commit.as_deref(), Some(f.anchor.as_str()));
    assert_eq!(
        settled.receipt.phase,
        ProductIntegrationRefPhase::Reconciled
    );
    assert_eq!(settled.receipt.claimed_at, original.claimed_at);
    assert!(
        settled
            .receipt
            .note
            .as_deref()
            .is_some_and(|note| note.contains("writer unknown"))
    );
    assert_eq!(git(&f.root, &["rev-parse", target])?, f.anchor);
    let journal = f.board.integration_ref_recovery(&recovery)?;
    assert_eq!(journal.unresolved, []);
    assert_eq!(journal.recently_reconciled, vec![settled.receipt]);
    assert!(reconcile().await.is_err());
    Ok(())
}

fn supersede_candidate(f: &Fixture, project: &legion_contracts::ids::ProjectId) -> TestResult {
    let release = f.board.get_release(project)?;
    let old = release.current_candidate.ok_or("current candidate")?;
    let mut content = old.content;
    content.title = "Replacement combined source".into();
    let replacement = f.board.apply_release_command(
        &f.actor.subject,
        &f.actor.session_id,
        &request(
            &old.baseline_id,
            "replace-during-recovery",
            release.revision,
            &json!({ "type": "createCandidate", "content": content }),
        )?,
    )?;
    assert_ne!(
        replacement
            .current_candidate
            .ok_or("replacement candidate")?
            .candidate_id,
        f.candidate
    );
    Ok(())
}

async fn refuse_untrusted(f: &Fixture, input: &ProductAdvanceIntegrationRefInput) -> TestResult {
    let (reader, revoked) = {
        let conn = f.orch.sink().db().lock().map_err(|_| "db")?;
        let reader = issue_scoped_session(
            &conn,
            IssueSessionInput {
                subject: Some("reader".into()),
                scopes: vec!["orchestration:read".into()],
                ..IssueSessionInput::default()
            },
        )?;
        let revoked =
            issue_scoped_session(&conn, IssueSessionInput::default().with_subject("revoked"))?;
        assert!(revoke_session(&conn, &revoked.session_id)?);
        (reader, revoked)
    };
    for actor in [reader, revoked] {
        let denied = f
            .board
            .advance_integration_ref(input, &actor.subject, &actor.session_id)
            .await
            .expect_err("current human operate required");
        assert!(
            denied
                .message
                .contains("current human session with workflow and source control write access"),
            "{}",
            denied.message
        );
    }
    Ok(())
}
async fn ready() -> Result<Fixture, Box<dyn std::error::Error>> {
    let (temp, orch, board, root) = setup_m2_board()?;
    std::fs::write(
        std::path::Path::new(&root).join("combined-check.mjs"),
        "console.log('combined-ok');\n",
    )?;
    git(&root, &["add", "combined-check.mjs"])?;
    git(&root, &["commit", "-m", "scoped combined verification"])?;
    let delivered = Box::pin(acceptance_support::accept_current_source(&orch, &board)).await?;
    let anchor = git(&root, &["rev-parse", "HEAD"])?;
    let (baseline, actor) = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        (
            baseline(&conn)?,
            issue_scoped_session(
                &conn,
                IssueSessionInput::default().with_subject("integration-operator"),
            )?,
        )
    };
    let created=board.apply_release_command(&actor.subject,&actor.session_id,&request(&baseline,"candidate",0,
        &json!({"type":"createCandidate","content":{"title":"Combined source","acceptedChangeReceiptIds":[delivered.delivery_receipt.id],
            "capabilityIds":["service"],"artifactIdentity":"build:combined","sourceIdentity":format!("commit:{anchor}"),"destination":"fixture",
            "criteria":[{"id":"combined","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Run combined committed source",
                "expectedObservation":"Combined native check passes","accessReady":true,"nativeCheck":{"argv":["node","combined-check.mjs"],"expectedExitCode":0,"expectedStdout":"combined-ok\n"}}]}}))?)?;
    let candidate = created.current_candidate.ok_or("candidate")?;
    let observed=board.apply_release_command(&actor.subject,&actor.session_id,&request(&baseline,"ancestry",created.revision,
        &json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{
            "kind":"integration","integratedReceiptIds":[delivered.delivery_receipt.id],"artifactIdentity":"build:combined","sourceIdentity":format!("commit:{anchor}"),
            "destination":"fixture","result":"passed","boundary":"real","procedure":"Native exact ancestry","observationSummary":"Native accepted commit included",
            "limitations":"Local ancestry, separate combined Check","gitIntegrationAnchor":anchor}}))?)?;
    let check: RunReleaseNativeCheckInput = serde_json::from_value(
        json!({"projectId":PROJECT,"commandId":"combined-check","expectedRevision":observed.revision,
        "expectedBaselineId":baseline,"candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"criterionId":"combined"}),
    )?;
    let receipt = board
        .run_release_native_check(&actor.subject, &actor.session_id, &check)
        .await?;
    let current = board.get_release(&check.project_id)?;
    board.apply_release_command(&actor.subject,&actor.session_id,&request(&baseline,"verification",current.revision,
        &json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{
            "kind":"verification","criterionId":"combined","nativeCheckReceiptId":receipt.receipt_id,"artifactIdentity":"build:combined","sourceIdentity":format!("commit:{anchor}"),
            "destination":"fixture","result":"passed","boundary":"real","procedure":"Run combined committed source","observationSummary":"Reviewed exact native receipt",
            "limitations":"Native direct process endpoint evidence"}}))?)?;
    Ok(Fixture {
        _temp: temp,
        orch,
        board,
        root,
        actor,
        candidate: candidate.candidate_id,
        anchor,
    })
}
fn request(
    baseline: &str,
    id: &str,
    revision: u64,
    action: &Value,
) -> Result<ProductReleaseCommandInput, serde_json::Error> {
    serde_json::from_value(
        json!({"projectId":PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":baseline,"action":action}),
    )
}
