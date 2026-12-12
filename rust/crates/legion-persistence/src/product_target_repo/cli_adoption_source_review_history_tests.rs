use super::super::{ProductIntentBundle, bundle_checksum};
use super::{HistoricalRow, Kind, Result, Unavailable, commitment, identity, tests, title_tests};
use crate::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};
use legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt as Receipt;
use serde_json::{Value, json};
fn hash(value: &impl serde::Serialize) -> Result<String> {
    Ok(super::hash(&serde_json::to_vec(value)?))
}
fn seal(receipt: &mut Receipt) -> Result<()> {
    let proof = &mut receipt.input.proposal.proof;
    proof.proof_digest.clear();
    proof.proof_digest = hash(proof)?;
    receipt.input.proposal.proposal_digest =
        crate::workflow_board_repo::cli_source_revision::proposal_digest(&receipt.input.proposal)
            .expect("proposal digest");
    if let Some(reference) = receipt.source_revision.as_mut() {
        reference.subject_digest = hash(&receipt.input)?;
    }
    receipt.receipt_digest.clear();
    receipt.receipt_digest = hash(receipt)?;
    Ok(())
}
pub(super) fn receipt(reject: bool) -> Result<Receipt> {
    let title = title_tests::receipt();
    let mut receipt: Receipt = serde_json::from_value(
        json!({"input":{"commandId":"source-review","proposal":{"schemaVersion":"selectedSpecTitle/v1","proposalId":"source-proposal","expectedSourceEpoch":null,"proposalDigest":"","proof":{"schemaVersion":1,"authority":"none","observationBoundary":"capturedSourceScan","receipt":title,"cardRevision":title.revision,"specDigest":title.spec_digest,"originalCapture":{"captureVersion":1,"sourceDigest":title.subject.imported_source_digest,"fileCount":3,"omittedFileCount":0,"manifestDigest":super::hash(b"original manifest")},"currentCapture":{"captureVersion":1,"sourceDigest":title.subject.current_source_digest,"fileCount":3,"omittedFileCount":0,"manifestDigest":super::hash(b"current manifest")},"originalSpecDigest":super::hash(b"old raw spec"),"reconstructedSpecDigest":super::hash(b"old raw spec"),"reconstructedSourceDigest":title.subject.imported_source_digest,"capturedPartCount":5,"capturedSyntheticPartCount":2,"status":"proven","blockers":[],"proofDigest":""}},"decision":if reject {"reject"}else{"accept"},"reason":"Explicit original source review reason"},"reviewedBy":"public-reviewer","reviewedAt":"2026-11-29T00:00:01Z","sourceRevision":if reject {Value::Null}else{json!({"epochId":"source-review","subjectDigest":"","sourceDigest":title.subject.current_source_digest})},"mappingReceiptId":if reject {Value::Null}else{json!("source-review:source-review")},"receiptDigest":""}),
    )?;
    seal(&mut receipt)?;
    Ok(receipt)
}
pub(super) fn bundle(mixed: u8, reject: bool, unavailable: bool) -> Result<ProductIntentBundle> {
    let mut bundle = title_tests::bundle(mixed, false)?;
    let raw = serde_json::to_string(&receipt(reject)?)?;
    let mut row = HistoricalRow {
        source_project_id: "source".into(),
        card_id: "source-card".into(),
        kind: Kind::SourceRevisionReview,
        record_id: "source-review".into(),
        payload_byte_length: if unavailable {
            super::MAX_ROW_BYTES as u64 + 1
        } else {
            raw.len() as u64
        },
        payload_digest: (!unavailable).then(|| super::hash(raw.as_bytes())),
        payload_json: (!unavailable).then_some(raw),
        unavailable_reason: unavailable.then_some(Unavailable::RecordPayloadTooLarge),
        identity_digest: String::new(),
    };
    row.identity_digest = identity(&row)?;
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    if mixed == 0 {
        history
            .records
            .retain(|r| r.kind != Kind::SourceTitleReconciliation);
    }
    history.records.push(row);
    history.unavailable_record_count += u64::from(unavailable);
    history.schema_version = "legioncode-cli-adoption-history/v7".into();
    history.digest = commitment(history)?;
    bundle.schema_version = 12;
    bundle.checksum = bundle_checksum(12, &bundle.intent)?;
    Ok(bundle)
}
#[test]
fn source_review_v12_cold_mixed_and_unavailable_decisions_never_restore_authority() -> Result<()> {
    for mixed in 0..3 {
        for reject in [false, true] {
            for unavailable in [false, true] {
                let original = bundle(mixed, reject, unavailable)?;
                let temp = tempfile::tempdir().expect("cold");
                let path = temp.path().join("cold.sqlite");
                {
                    let dest = SqliteStore::open(&path).expect("destination");
                    restore_product_intent(dest.connection(), "destination", &original)?;
                    dest.close().expect("close");
                }
                let cold = SqliteStore::open(&path).expect("reopen");
                let actual =
                    export_product_intent(cold.connection(), "destination")?.expect("reexport");
                assert_eq!(actual.schema_version, 12);
                assert_eq!(
                    serde_json::to_value(actual.intent.cli_adoption_history)?,
                    serde_json::to_value(original.intent.cli_adoption_history)?
                );
                tests::no_live_authority(cold.connection())?;
                assert_eq!(
                    crate::workflow_board_repo::cli_source_revision::current_ref(
                        cold.connection(),
                        "source-card"
                    )
                    .expect("no epoch"),
                    None
                );
            }
        }
    }
    Ok(())
}
fn mutate_payload(bundle: &mut ProductIntentBundle, mutate: impl FnOnce(&mut Value)) -> Result<()> {
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    let row = history
        .records
        .iter_mut()
        .find(|r| r.kind == Kind::SourceRevisionReview)
        .expect("review");
    let mut payload: Value = serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
    mutate(&mut payload);
    let raw = serde_json::to_string(&payload)?;
    row.payload_byte_length = raw.len() as u64;
    row.payload_digest = Some(super::hash(raw.as_bytes()));
    row.payload_json = Some(raw);
    row.identity_digest = identity(row)?;
    Ok(())
}
#[test]
fn source_review_rejects_resealed_downgrades_scope_disposition_and_private_fields() -> Result<()> {
    for change in 0..13 {
        let mut changed = bundle(1, false, false)?;
        match change {
            0 => changed.schema_version = 11,
            1 => {
                changed
                    .intent
                    .cli_adoption_history
                    .as_mut()
                    .expect("history")
                    .schema_version = "legioncode-cli-adoption-history/v6".into();
            }
            2 => changed
                .intent
                .cli_adoption_history
                .as_mut()
                .expect("history")
                .records
                .retain(|r| r.kind != Kind::SourceRevisionReview),
            _ => mutate_payload(&mut changed, |p| {
                match change {
                    3 => p["actorSession"] = json!("private-session"),
                    4 => {
                        p["input"]["proposal"]["proof"]["receipt"]["subject"]["cardId"] =
                            json!("foreign");
                    }
                    5 => p["input"]["decision"] = json!("reject"),
                    6 => {
                        p["sourceRevision"]["sourceDigest"] = json!(super::hash(b"foreign source"));
                    }
                    7 => p["input"]["reason"] = json!(" "),
                    8 => p["input"]["proposal"]["proof"]["status"] = json!("blocked"),
                    9 => {
                        p["input"]["proposal"]["proof"]["originalCapture"]["omittedFileCount"] =
                            json!(1);
                    }
                    10 => {
                        p["input"]["proposal"]["proof"]["receipt"]["acceptedBySession"] =
                            json!("private nested session");
                    }
                    11 => p["reviewedAt"] = json!("not-a-date"),
                    _ => {
                        p["input"]["proposal"]["proof"]["reconstructedSourceDigest"] =
                            json!(super::hash(b"wrong reconstruction"));
                    }
                }
                if !matches!(change, 3 | 10) {
                    let mut typed: Receipt =
                        serde_json::from_value(p.clone()).expect("typed mutation");
                    seal(&mut typed).expect("reseal");
                    *p = serde_json::to_value(typed).expect("value");
                }
            })?,
        }
        let history = changed
            .intent
            .cli_adoption_history
            .as_mut()
            .expect("history");
        history.digest = commitment(history)?;
        changed.checksum =
            super::super::canonical_digest(&(changed.schema_version, &changed.intent))?;
        let dest = SqliteStore::open_in_memory().expect("destination");
        assert!(
            restore_product_intent(dest.connection(), "destination", &changed).is_err(),
            "accepted mutation {change}"
        );
        tests::no_live_authority(dest.connection())?;
    }
    Ok(())
}

pub(super) fn seed(conn: &rusqlite::Connection) -> Result<()> {
    let receipt = receipt(false)?;
    conn.execute("INSERT INTO workflow_board_cli_source_revision_proposals(proposal_id,card_id,actor_session,proposal_json) VALUES(?1,'source-card','private-review-session',?2)",rusqlite::params![receipt.input.proposal.proposal_id,serde_json::to_string(&receipt.input.proposal)?])?;
    conn.execute("INSERT INTO workflow_board_cli_source_reviews(command_id,proposal_id,card_id,actor_session,receipt_json) VALUES(?1,?2,'source-card','private-review-session',?3)",rusqlite::params![receipt.input.command_id,receipt.input.proposal.proposal_id,serde_json::to_string(&receipt)?])?;
    Ok(())
}
