use super::{ACTOR, Artifact, LIMITATIONS, NativeRelease, OUTPUT, PROJECT, TestResult, git};
use legion_contracts::{
    ids::ProjectId,
    workflow_board::release::{
        ProductReleaseNativeCheckPhase, ProductReleaseObservationResult, RunReleaseNativeCheckInput,
    },
};
use serde_json::{Value, json};
use std::path::Path;

pub(super) const PROCEDURE: &str = "Execute node app.cjs from the exact clean committed candidate workspace; require exit zero and exact LOCAL_RELEASE_READY followed by newline. This is source execution, not installed-package verification.";

pub(super) async fn drain(
    orchestrator: Option<&std::sync::Arc<legion_orchestrator::Orchestrator>>,
) -> TestResult {
    if let Some(orchestrator) = orchestrator {
        let worker = orchestrator.manual_outbox_worker(
            legion_server_runtime::RuntimeOutboxExecutor::new(orchestrator.clone()),
            legion_orchestrator::outbox::OutboxWorkerOptions {
                worker_id: "native-local-release-fixture".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        );
        assert_eq!(worker.drain().await?.failed_attempts, 0);
    }
    Ok(())
}

pub(super) fn assert_accepted_commit_proofs(
    orchestrator: &legion_orchestrator::Orchestrator,
    receipts: &[String],
) -> TestResult {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    for receipt in receipts {
        let retained:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_delivery_commit_proofs WHERE receipt_id=?1 AND proof_version=1 AND boundary='raw-git-tree-endpoints-v1')",[receipt],|row|row.get(0))?;
        assert!(
            retained,
            "Accepted receipt {receipt} has no exact native source proof; no retroactive upgrade permitted"
        );
    }
    Ok(())
}

pub(super) fn integrate_source(
    root: &Path,
    artifact: &Artifact,
) -> Result<String, Box<dyn std::error::Error>> {
    let anchor = artifact
        .source
        .strip_prefix("git:")
        .filter(|oid| legion_persistence::product_release_repo::git_integration::exact_commit(oid))
        .ok_or("Exact artifact source commit required")?;
    git(
        root,
        &["-c", "core.autocrlf=false", "merge", "--ff-only", anchor],
    )?;
    assert_eq!(
        String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?.trim(),
        anchor
    );
    assert_eq!(
        git(root, &["status", "--porcelain", "--untracked-files=no"])?,
        b""
    );
    Ok(format!("commit:{anchor}"))
}

pub(super) async fn collect(release: &NativeRelease<'_>, candidate: &Value) -> TestResult {
    let anchor = release
        .source_identity
        .strip_prefix("commit:")
        .ok_or("Exact native source required")?;
    let integrated=release.apply("native-git-inclusion",json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"integration","gitIntegrationAnchor":anchor,"integratedReceiptIds":release.receipts,"artifactIdentity":release.artifact.identity,"sourceIdentity":release.source_identity,"destination":release.destination.to_string_lossy(),"result":"passed","boundary":"real","procedure":"Bounded native Git ancestry inspection of both exact accepted commits at the approved anchor","observationSummary":"Native Git inclusion of both accepted source commits","limitations":LIMITATIONS}}))?;
    let proof = &integrated["currentCandidate"]["observations"]
        .as_array()
        .ok_or("observations")?
        .last()
        .ok_or("integration")?["gitIntegrationProof"];
    assert_eq!(proof["anchorCommit"], anchor);
    assert_eq!(
        proof["acceptedChanges"]
            .as_array()
            .ok_or("accepted proof")?
            .len(),
        2
    );
    assert_eq!(integrated["currentCandidate"]["integrationVerified"], true);
    assert!(
        !release.destination.exists(),
        "No delivery before source verification"
    );
    let input: RunReleaseNativeCheckInput = serde_json::from_value(
        json!({"projectId":PROJECT,"commandId":"local-trusted-native-check","expectedRevision":integrated["revision"],"expectedBaselineId":release.baseline,"candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"criterionId":"payload-check"}),
    )?;
    let receipt = release
        .board
        .run_release_native_check(ACTOR, release.session, &input)
        .await?;
    assert_eq!(receipt.phase, ProductReleaseNativeCheckPhase::Completed);
    assert_eq!(
        receipt.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    assert_eq!(receipt.exit_code, Some(0));
    assert_eq!(
        receipt.stdout_digest.as_deref(),
        Some(super::sha256_prefixed(OUTPUT).as_str())
    );
    assert_eq!(receipt.source_identity, release.source_identity);
    assert_eq!(
        receipt.source_digest_after.as_ref(),
        Some(&receipt.source_digest)
    );
    assert_eq!(
        receipt.runner_digest_after.as_ref(),
        Some(&receipt.runner_digest)
    );
    let snapshot = release.board.get_release(&ProjectId::new(PROJECT)?)?;
    assert_eq!(
        snapshot.revision, input.expected_revision,
        "Collection alone cannot record a criterion observation"
    );
    assert_eq!(
        snapshot
            .current_candidate
            .ok_or("candidate")?
            .observations
            .len(),
        1
    );
    assert!(
        release
            .observe(
                "unreceipted-native-criterion",
                candidate,
                "verification",
                Some("payload-check"),
                &release.artifact.identity,
                PROCEDURE
            )
            .is_err()
    );
    let observed=release.apply("trusted-native-payload-proof",json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"verification","criterionId":"payload-check","nativeCheckReceiptId":receipt.receipt_id,"artifactIdentity":release.artifact.identity,"sourceIdentity":release.source_identity,"destination":release.destination.to_string_lossy(),"result":"passed","boundary":"real","procedure":PROCEDURE,"observationSummary":"Native receipt measured exit zero, exact approved stdout and unchanged clean source and runner endpoints","limitations":receipt.limitations}}))?;
    let last = &observed["currentCandidate"]["observations"]
        .as_array()
        .ok_or("observations")?
        .last()
        .ok_or("verification")?["input"];
    assert_eq!(last["nativeCheckReceiptId"], receipt.receipt_id);
    assert_eq!(observed["currentCandidate"]["deliveryObserved"], false);
    assert_eq!(observed["targetCompletion"]["status"], "incomplete");
    Ok(())
}
