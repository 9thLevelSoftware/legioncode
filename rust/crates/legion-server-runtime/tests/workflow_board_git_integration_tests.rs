#![forbid(unsafe_code)]
#[path = "workflow_board_m2_support/mod.rs"]
mod support;
#[path = "workflow_board_unchanged_support/mod.rs"]
mod unchanged_support;
use support as workflow_board_m2_support;
#[path = "workflow_board_git_integration_support/mod.rs"]
mod acceptance_support;
#[path = "workflow_board_git_integration_support/accepted_commit.rs"]
mod accepted_commit;
#[path = "workflow_board_git_integration_support/integration_ref.rs"]
mod integration_ref;
#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::release::ProductReleaseCommandInput;
use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
use serde_json::{Value, json};
use support::{TestResult, setup_m2_board};
const PROJECT: &str = "proj-board-1";
const NOW: &str = "2026-11-28T00:00:00.000Z";
fn git(root: &str, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().into())
}
fn baseline(conn: &rusqlite::Connection) -> Result<String, Box<dyn std::error::Error>> {
    let command = |revision, action| ProductTargetCommand {
        project_id: PROJECT.into(),
        command_id: format!("p-{revision}"),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let draft=apply_product_command(conn,&command(0,serde_json::from_value(json!({"type":"saveDraft","target":{"title":"Service","purpose":"Deliver","users":["Owners"],"outcomes":["Available"],"constraints":[],"exclusions":[],"finishConditions":["Available"],"capabilities":[{"id":"service","title":"Service","outcome":"Available"}],"journeys":[],"requirements":[]}}))?),NOW)?.draft.ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            1,
            serde_json::from_value(json!({"type":"submitDraft","baselineId":draft.baseline_id}))?,
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            2,
            serde_json::from_value(
                json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
            )?,
        ),
        NOW,
    )?;
    Ok(draft.baseline_id)
}
#[tokio::test]
async fn native_git_integration_proves_exact_accepted_commit_membership_and_replays() -> TestResult
{
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let accepted = git(&root, &["rev-parse", "HEAD"])?;
    let delivered = Box::pin(acceptance_support::accept_current_source(&orch, &board)).await?;
    let receipt_id = delivered.delivery_receipt.id;
    std::fs::write(
        std::path::Path::new(&root).join("integrated.txt"),
        "integration anchor",
    )?;
    git(&root, &["add", "integrated.txt"])?;
    git(&root, &["commit", "-m", "integration anchor"])?;
    let anchor = git(&root, &["rev-parse", "HEAD"])?;
    let baseline = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        baseline(&conn)?
    };
    let request = |id: &str,
                   revision,
                   action: Value|
     -> Result<ProductReleaseCommandInput, Box<dyn std::error::Error>> {
        Ok(serde_json::from_value(
            json!({"projectId":ProjectId::new(PROJECT)?,"commandId":id,"expectedRevision":revision,"expectedBaselineId":baseline,"action":action}),
        )?)
    };
    let created=board.apply_release_command("local","local",&request("candidate",0,json!({"type":"createCandidate","content":{"title":"Release","acceptedChangeReceiptIds":[receipt_id],"capabilityIds":["service"],"artifactIdentity":"build:A","sourceIdentity":format!("commit:{anchor}"),"destination":"fixture","criteria":[{"id":"ready","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Observe ready","expectedObservation":"Ready","accessReady":true}]}}))?).map_err(|error|format!("candidate creation: {error:?}"))?;
    let candidate = created.current_candidate.ok_or("candidate")?;
    assert!(board.get_release(&ProjectId::new(PROJECT)?).is_ok());
    let action = json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"integration","integratedReceiptIds":[receipt_id],"artifactIdentity":"build:A","sourceIdentity":format!("commit:{anchor}"),"destination":"fixture","result":"passed","boundary":"real","procedure":"Verify exact Git membership","observationSummary":"Selected accepted commit is included at the approved anchor","limitations":"Local Git ancestry only; no deployment or semantic verification","gitIntegrationAnchor":anchor}});
    let input = request("integration", 1, action)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        assert!(
            legion_persistence::product_release_repo::apply_release_command(
                &conn, &input, "local", "local", NOW
            )
            .is_err()
        );
    }
    let before_status = git(&root, &["status", "--porcelain"])?;
    let observed = board
        .apply_release_command("local", "local", &input)
        .map_err(|error| format!("native Git collection: {error:?}"))?;
    let value = serde_json::to_value(&observed)?;
    assert_eq!(
        value["currentCandidate"]["observations"][0]["gitIntegrationProof"]["anchorCommit"],
        anchor
    );
    assert_eq!(
        value["currentCandidate"]["observations"][0]["gitIntegrationProof"]["acceptedChanges"][0]["commitSha"],
        accepted
    );
    assert_eq!(
        board.apply_release_command("local", "local", &input)?,
        observed
    );
    let proof = observed
        .current_candidate
        .as_ref()
        .ok_or("candidate")?
        .observations[0]
        .git_integration_proof
        .as_ref()
        .ok_or("proof")?;
    assert_eq!(proof.accepted_changes[0].verification_version, Some(1));
    assert!(
        proof.accepted_changes[0]
            .accepted_source_digest
            .as_deref()
            .is_some_and(|value| value.starts_with("sha256:"))
    );
    missing_native_proof_is_not_inferred(&board, &orch, &input, proof)?;
    current_receipt_guards(&board, &orch, &input, proof)?;
    unrelated_and_missing(
        &board,
        &root,
        &input,
        observed.current_candidate.as_ref().ok_or("candidate")?,
    )?;
    assert_eq!(
        board.apply_release_command("local", "local", &input)?,
        observed
    );
    assert_eq!(git(&root, &["status", "--porcelain"])?, before_status);
    assert_eq!(git(&root, &["rev-parse", "HEAD"])?, anchor);
    Ok(())
}

fn current_receipt_guards(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    input: &ProductReleaseCommandInput,
    proof: &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
) -> TestResult {
    let receipt_id = &proof.accepted_changes[0].receipt_id;
    let mut stale = input.clone();
    stale.command_id = "stale-revision".into();
    assert!(
        board
            .apply_release_command("local", "local", &stale)
            .is_err()
    );
    stale.expected_revision = 2;
    stale.command_id = "changed-receipt".into();
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_delivery_receipts SET product_snapshot_digest='changed-source' WHERE id=?1",[&receipt_id])?;
        assert!(
            legion_persistence::product_release_repo::apply_release_command_collected(
                &conn,
                &stale,
                "local",
                "local",
                NOW,
                Some(proof)
            )
            .is_err()
        );
    }
    let dirty = board
        .apply_release_command("local", "local", &stale)
        .expect_err("the base HEAD cannot prove inclusion of an accepted dirty snapshot");
    assert!(
        dirty
            .message
            .contains("dirty or unverifiable source snapshot"),
        "{dirty:?}"
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_delivery_receipts SET product_snapshot_digest=?2,status='stale' WHERE id=?1",rusqlite::params![receipt_id,&proof.accepted_changes[0].source_digest])?;
    }
    assert!(
        board
            .apply_release_command("local", "local", &stale)
            .is_err()
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "UPDATE workflow_board_delivery_receipts SET status='shipped' WHERE id=?1",
            [&receipt_id],
        )?;
    }
    let legion_contracts::workflow_board::release::ProductReleaseAction::RecordObservation {
        observation,
        ..
    } = &mut stale.action
    else {
        return Err("observation".into());
    };
    observation.git_integration_anchor = Some(proof.accepted_changes[0].commit_sha.clone());
    assert!(
        board
            .apply_release_command("local", "local", &stale)
            .is_err()
    );
    Ok(())
}
fn missing_native_proof_is_not_inferred(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    input: &ProductReleaseCommandInput,
    proof: &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
) -> TestResult {
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("SAVEPOINT missing_commit_proof")?;
        conn.execute(
            "DELETE FROM workflow_board_delivery_commit_proofs WHERE receipt_id=?1",
            [&proof.accepted_changes[0].receipt_id],
        )?;
    }
    let mut fresh = input.clone();
    fresh.command_id = "unverified-legacy-alias".into();
    fresh.expected_revision = 2;
    let result = board.apply_release_command("local", "local", &fresh);
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("ROLLBACK TO missing_commit_proof; RELEASE missing_commit_proof")?;
    }
    let error =
        result.expect_err("A clean HEAD alias cannot upgrade an unverified historical receipt");
    assert!(error.message.contains("versioned native exact-commit"));
    Ok(())
}
fn unrelated_and_missing(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &str,
    input: &ProductReleaseCommandInput,
    candidate: &legion_contracts::workflow_board::release::ProductReleaseCandidate,
) -> TestResult {
    let tree = git(root, &["rev-parse", "HEAD^{tree}"])?;
    let unrelated = git(root, &["commit-tree", &tree, "-m", "unrelated root"])?;
    let mut revision = 2;
    for (index, anchor) in [unrelated, "0000000000000000000000000000000000000000".into()]
        .into_iter()
        .enumerate()
    {
        let mut content = candidate.content.clone();
        content.source_identity = format!("commit:{anchor}");
        let mut create = input.clone();
        create.command_id = format!("candidate-refusal-{index}");
        create.expected_revision = revision;
        create.action =
            serde_json::from_value(json!({"type":"createCandidate","content":content}))?;
        let next = board
            .apply_release_command("local", "local", &create)?
            .current_candidate
            .ok_or("candidate")?;
        revision += 1;
        let mut invalid = input.clone();
        invalid.command_id = format!("unrelated-or-missing-{index}");
        invalid.expected_revision = revision;
        let legion_contracts::workflow_board::release::ProductReleaseAction::RecordObservation {
            candidate_id,
            candidate_digest,
            observation,
        } = &mut invalid.action
        else {
            return Err("observation".into());
        };
        candidate_id.clone_from(&next.candidate_id);
        candidate_digest.clone_from(&next.digest);
        observation.source_identity = format!("commit:{anchor}");
        observation.git_integration_anchor = Some(anchor);
        assert!(
            board
                .apply_release_command("local", "local", &invalid)
                .is_err()
        );
        let current = board.get_release(&ProjectId::new(PROJECT)?)?;
        assert_eq!(current.revision, revision);
        assert!(
            !current
                .current_candidate
                .ok_or("candidate")?
                .integration_verified
        );
        if index == 1 {
            let legion_contracts::workflow_board::release::ProductReleaseAction::RecordObservation{observation,..}=&mut invalid.action else{return Err("observation".into())};
            observation.git_integration_anchor = None;
            invalid.command_id = "explicit-legacy-manual".into();
            let manual = board
                .apply_release_command("local", "local", &invalid)?
                .current_candidate
                .ok_or("candidate")?;
            assert!(manual.integration_verified);
            assert_eq!(manual.observations[0].git_integration_proof, None);
        }
    }
    Ok(())
}
