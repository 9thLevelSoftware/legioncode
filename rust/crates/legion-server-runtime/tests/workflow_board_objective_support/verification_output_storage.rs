use super::super::{Context, TestResult};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_verification_output as output, planned_check_claims as claims,
};
use serde_json::json;
pub(super) fn prove(
    context: Context<'_>,
    card: &legion_contracts::ids::WorkflowCardId,
) -> TestResult {
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let source = output::derive(&conn, card.as_str(), "task-command-0")?;
    assert_derived(&source);
    let hash = |value: &str| legion_workflows::sha256_prefixed(value.as_bytes());
    let subject = claims::Subject {
        project_id: source.project_id.clone(),
        card_id: source.card_id.clone(),
        check_id: source.check_id.clone(),
        receipt_id: "output-receipt".into(),
        checkout_digest: hash("checkout"),
        card_revision: source.card_revision,
        plan_approval_id: Some(source.plan_approval_id.clone()),
        plan_digest: Some(source.plan_digest.clone()),
        spec_digest: repo::get_card_detail(&conn, card.as_str())?
            .card
            .spec_digest,
        argv_digest: source.argv_digest.clone(),
        source_snapshot_digest: hash("before-product"),
        source_inputs_digest: hash("before-source"),
        runner_digest: hash("runner"),
    };
    let claims::Admission::New(owner) = claims::claim(
        &conn,
        "output-claim",
        &subject,
        "storage-test-host",
        "2026-11-29T00:00:00Z",
    )?
    else {
        return Err("owner".into());
    };
    let mut input: output::EvidenceInput = serde_json::from_value(
        json!({"commandId":"storage-command","requestDigest":hash("request"),"exitCode":0,"stdoutDigest":hash("stdout"),"source":source,"claimId":"output-claim","receiptId":"output-receipt","checkoutDigest":subject.checkout_digest,"runnerDigest":subject.runner_digest,"beforeProductSnapshotDigest":subject.source_snapshot_digest,"afterProductSnapshotDigest":hash("after-product"),"beforeSourceInputsDigest":subject.source_inputs_digest,"afterSourceInputsDigest":hash("after-source"),"beforeInventoryDigest":hash("before-inventory"),"afterInventoryDigest":hash("after-inventory"),"before":null,"after":{"sha256":hash("observed-output"),"mode":"native:666","bytes":15},"integrity":"untrusted","confidentiality":"sealed","observedBoundary":"native-check-product-inputs-plus-exact-output/v1"}),
    )?;
    assert!(output::record_native(&conn, &owner, &input, "2026-11-29T00:00:00Z").is_err());
    claims::settle(
        &conn,
        &owner,
        claims::EndState::Ended,
        "Storage fixture supplies the exact native ended-owner boundary",
        "2026-11-29T00:00:00Z",
    )?;
    for field in ["cardRevision", "commandIndex", "sourceTaskDigest"] {
        let mut raw = serde_json::to_value(&input)?;
        raw["source"][field] = if field == "sourceTaskDigest" {
            json!(hash("substituted"))
        } else {
            json!(if field == "cardRevision" {
                source.card_revision + 1
            } else {
                1
            })
        };
        let changed = serde_json::from_value(raw)?;
        assert!(
            output::record_native(&conn, &owner, &changed, "2026-11-29T00:00:00Z").is_err(),
            "{field}"
        );
    }
    let original = input.before_product_snapshot_digest.clone();
    input.before_product_snapshot_digest = hash("older-snapshot");
    assert!(output::record_native(&conn, &owner, &input, "2026-11-29T00:00:00Z").is_err());
    input.before_product_snapshot_digest = original;
    let recorded = output::record_native(&conn, &owner, &input, "2026-11-29T00:00:00Z")?;
    assert_eq!(
        output::record_native(&conn, &owner, &input, "2026-11-29T00:00:00Z")?,
        recorded
    );
    assert_passive_validation(
        &recorded,
        &claims::read(&conn, "output-claim")?.ok_or("ended claim")?,
    )?;
    assert_eq!(
        output::read(&conn, "output-receipt")?.as_ref(),
        Some(&recorded)
    );
    assert_immutable(&conn);
    let ordinary: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE id='output-receipt'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(ordinary, 0);
    assert_eq!(
        recorded.input.after_product_snapshot_digest,
        input.after_product_snapshot_digest
    );
    Ok(())
}

fn assert_derived(source: &output::SourceSubject) {
    assert_eq!(source.command_index, 0);
    assert_eq!(
        source.command_fingerprint,
        "27e864e8f77a9d99018c0d4be1e627bed164b39b30249c308cc6319a03729bc5"
    );
    assert_eq!(source.task_id, "task");
    assert_eq!(source.output_path, "data/result.json");
    assert_ne!(source.source_refs, []);
}

fn assert_passive_validation(record: &output::Receipt, claim: &claims::Record) -> TestResult {
    output::validate_historical_receipt(record, claim)?;
    let mut corrupt = record.clone();
    corrupt.receipt_digest = legion_workflows::sha256_prefixed(b"forged");
    assert!(output::validate_historical_receipt(&corrupt, claim).is_err());
    let mut corrupt_claim = claim.clone();
    corrupt_claim.record_digest = legion_workflows::sha256_prefixed(b"forged");
    assert!(output::validate_historical_receipt(record, &corrupt_claim).is_err());
    for never_started in [false, true] {
        let mut changed = claim.clone();
        if never_started {
            changed.settlement.as_mut().ok_or("settlement")?.state = claims::EndState::NeverStarted;
        } else {
            changed.subject.card_id = "foreign-card".into();
        }
        changed.record_digest.clear();
        changed.record_digest = legion_workflows::sha256_prefixed(&serde_json::to_vec(&changed)?);
        let mut receipt = record.clone();
        receipt
            .claim_record_digest
            .clone_from(&changed.record_digest);
        receipt.receipt_digest.clear();
        receipt.receipt_digest = legion_workflows::sha256_prefixed(&serde_json::to_vec(&receipt)?);
        assert!(output::validate_historical_receipt(&receipt, &changed).is_err());
    }
    Ok(())
}

fn assert_immutable(conn: &rusqlite::Connection) {
    assert!(
        conn.execute(
            "UPDATE workflow_board_verification_output_receipts SET record_json='{}'",
            []
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "DELETE FROM workflow_board_verification_output_receipts",
            []
        )
        .is_err()
    );
}
