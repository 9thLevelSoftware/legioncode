use super::*;

fn candidate() -> Result<ProductReleaseCandidate> {
    let source = format!("commit:{}", "a".repeat(40));
    let hash = format!("sha256:{}", "b".repeat(64));
    let check = json!({"argv":["native-test"],"expectedExitCode":0,"expectedStdout":"ok"});
    let check_digest = digest(&check)?;
    let observation = json!({"observationId":"observed","observedBy":"human","observedAt":"2026-11-29T00:00:01Z","input":{"kind":"verification","criterionId":"criterion","nativeCheckReceiptId":"receipt","artifactIdentity":"build","sourceIdentity":source,"destination":"integration","result":"passed","boundary":"real","observationSummary":"Native result","procedure":"Run the planned check","limitations":"Local boundary","integratedReceiptIds":[]}});
    Ok(serde_json::from_value(json!({
        "candidateId":"candidate","digest":"candidate-digest","baselineId":"baseline","baselineDigest":"baseline-digest","baselineCurrent":true,
        "content":{"title":"Candidate","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["capability"],"artifactIdentity":"build","sourceIdentity":source,"destination":"integration","criteria":[{"id":"criterion","subjectKind":"finishCondition","subjectId":"finished","phase":"preDelivery","procedure":"Run the planned check","expectedObservation":"ok","accessReady":true,"nativeCheck":check}]},
        "approvedBy":"human","approvedAt":"2026-11-29T00:00:00Z","observations":[observation],"integrationVerified":true,"preDeliveryReady":true,"deliveryObserved":false,"scopeVerified":false,"remainingCapabilityIds":[],"blockers":[],
        "nativeCheckReceipts":[{"receiptId":"receipt","commandId":"run-check","projectId":"project","candidateId":"candidate","candidateDigest":"candidate-digest","baselineId":"baseline","criterionId":"criterion","checkDigest":check_digest,"sourceIdentity":source,"checkoutDigest":hash,"sourceDigest":hash,"runnerDigest":hash,"authorizedBy":"human","claimedAt":"2026-11-29T00:00:00Z","phase":"completed","result":"passed","exitCode":0,"stdoutDigest":super::super::compute_prefixed_sha256(b"ok"),"stdoutExcerpt":"ok","stderrExcerpt":"","sourceDigestAfter":hash,"runnerDigestAfter":hash,"completedAt":"2026-11-29T00:00:01Z","limitations":"Local boundary"}]
    }))?)
}

#[test]
fn ref_authority_rejects_manual_stale_and_incomplete_native_check_proof() -> Result<()> {
    let original = candidate()?;
    let proof = native_check_evidence("project", &original)?;
    assert_eq!(proof.len(), 1);
    let digest_before = digest(&proof)?;
    for change in [
        "source",
        "runner",
        "candidate",
        "check",
        "phase",
        "outcome",
        "exit",
        "stdout",
        "observation",
        "boundary",
        "manual",
    ] {
        let mut candidate = original.clone();
        let receipt = &mut candidate.native_check_receipts[0];
        match change {
            "source"=>receipt.source_digest_after=Some("changed".into()),
            "runner"=>receipt.runner_digest_after=None,
            "candidate"=>receipt.candidate_digest="other".into(),
            "check"=>receipt.check_digest="other".into(),
            "phase"=>receipt.phase=ProductReleaseNativeCheckPhase::Claimed,
            "outcome"=>receipt.result=Some(ProductReleaseObservationResult::Failed),
            "exit"=>receipt.exit_code=Some(1),
            "stdout"=>receipt.stdout_digest=None,
            "observation"=>candidate.observations[0].input.native_check_receipt_id=Some("older".into()),
            "boundary"=>candidate.observations[0].input.boundary=legion_contracts::workflow_board::release::ProductReleaseObservationBoundary::Simulated,
            "manual"=>{candidate.content.criteria[0].native_check=None;candidate.observations[0].input.native_check_receipt_id=None;},
            _=>return Err(invalid("Unknown fixture mutation")),
        }
        assert!(
            native_check_evidence("project", &candidate).is_err(),
            "{change}"
        );
    }
    assert!(native_check_evidence("foreign-project", &original).is_err());
    let mut newer = original;
    newer.native_check_receipts[0].receipt_id = "later-native-receipt".into();
    newer.observations[0].input.native_check_receipt_id = Some("later-native-receipt".into());
    assert_ne!(
        digest(&native_check_evidence("project", &newer)?)?,
        digest_before
    );
    Ok(())
}

#[test]
fn manual_integration_observation_cannot_authorize_a_ref_without_native_ancestry() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    let mut candidate = candidate()?;
    let mut integration = candidate.observations[0].clone();
    integration.input.kind = ProductReleaseObservationKind::Integration;
    integration.input.criterion_id = None;
    integration.input.native_check_receipt_id = None;
    integration.input.git_integration_anchor = Some("a".repeat(40));
    integration.input.integrated_receipt_ids = vec!["accepted".into()];
    candidate.observations.push(integration);
    let before = conn.total_changes();
    let error = integration_evidence(&conn, "project", 1, &candidate)
        .expect_err("Human passing integration alone cannot authorize a Git ref");
    assert!(error.to_string().contains("Manual integration observation"));
    assert_eq!(conn.total_changes(), before);
    Ok(())
}
