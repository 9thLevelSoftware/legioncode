use super::super::{ProductIntentBundle, bundle_checksum};
use super::{
    HistoricalRow, Kind, Result, Unavailable, commitment, identity, source_review_tests, tests,
};
use crate::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};
use legion_contracts::workflow_board::WorkflowBoardCliSourceReturnReceipt as Receipt;
use serde_json::{Value, json};
fn hash(value: &impl serde::Serialize) -> Result<String> {
    Ok(super::hash(&serde_json::to_vec(value)?))
}
fn seal(receipt: &mut Receipt) -> Result<()> {
    receipt.input.subject.subject_digest =
        crate::workflow_board_repo::cli_source_return::subject_digest(&receipt.input.subject)
            .expect("subject digest");
    receipt.source_revision.subject_digest = hash(&receipt.input)?;
    receipt.receipt_digest.clear();
    receipt.receipt_digest = hash(receipt)?;
    Ok(())
}
fn envelope(later: bool) -> Result<Value> {
    let review = source_review_tests::receipt(false)?;
    let proof = &review.input.proposal.proof;
    let mut receipt: Receipt = serde_json::from_value(
        json!({"input":{"commandId":"archive-return","subject":{"schemaVersion":1,"projectId":"source","cardId":"source-card","expectedRevision":7,"expectedSpecDigest":proof.spec_digest,"expectedSourceEpoch":review.source_revision,"genesisReviewCommandId":review.input.command_id,"sourceCapture":proof.current_capture,"nativeTitle":proof.receipt.subject.proposed_title,"subjectDigest":""},"reason":"Explicit unchanged source reopening"},"revision":8,"specDigest":proof.spec_digest,"sourceRevision":{"epochId":"archive-return","subjectDigest":"","sourceDigest":proof.current_capture.source_digest},"returnedBy":"public-human","returnedAt":"2026-11-29T00:00:02Z","receiptDigest":""}),
    )?;
    seal(&mut receipt)?;
    if later {
        receipt.input.subject.expected_source_epoch = receipt.source_revision.clone();
        receipt.input.command_id = "archive-return-2".into();
        receipt.source_revision.epoch_id = "archive-return-2".into();
        receipt.input.subject.expected_revision = 10;
        receipt.revision = 11;
        seal(&mut receipt)?;
    }
    Ok(json!({"receipt":receipt,"sourceReview":review}))
}
fn bundle(mixed: u8, later: bool, unavailable: bool) -> Result<ProductIntentBundle> {
    let mut bundle = source_review_tests::bundle(mixed, false, false)?;
    let raw = serde_json::to_string(&envelope(later)?)?;
    let payload: Value = serde_json::from_str(&raw)?;
    let mut row = HistoricalRow {
        source_project_id: "source".into(),
        card_id: "source-card".into(),
        kind: Kind::SourceRevisionReturn,
        record_id: payload["receipt"]["input"]["commandId"]
            .as_str()
            .expect("command")
            .into(),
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
            .retain(|r| r.kind != Kind::SourceRevisionReview);
    }
    history.records.push(row);
    history.unavailable_record_count += u64::from(unavailable);
    history.schema_version = "legioncode-cli-adoption-history/v8".into();
    history.digest = commitment(history)?;
    bundle.schema_version = 13;
    bundle.checksum = bundle_checksum(13, &bundle.intent)?;
    Ok(bundle)
}
#[test]
fn source_return_v13_cold_mixed_unavailable_and_repeated_epochs_remain_passive() -> Result<()> {
    for mixed in 0..3 {
        for later in [false, true] {
            for unavailable in [false, true] {
                let original = bundle(mixed, later, unavailable)?;
                let temp = tempfile::tempdir().expect("cold");
                let path = temp.path().join("restored.sqlite");
                {
                    let dest = SqliteStore::open(&path).expect("destination");
                    restore_product_intent(dest.connection(), "destination", &original)?;
                    dest.close().expect("close");
                }
                let cold = SqliteStore::open(&path).expect("reopen");
                let actual =
                    export_product_intent(cold.connection(), "destination")?.expect("reexport");
                assert_eq!(actual.schema_version, 13);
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
fn mutate(bundle: &mut ProductIntentBundle, change: usize) -> Result<()> {
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    let row = history
        .records
        .iter_mut()
        .find(|r| r.kind == Kind::SourceRevisionReturn)
        .expect("return");
    let mut payload: Value = serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
    match change {
        3 => payload["adapter"] = json!("localImmutableDirectory"),
        4 => payload["receipt"]["actorSession"] = json!("private-session"),
        5 => payload["sourceReview"]["reviewedBySession"] = json!("private-review-session"),
        6 => payload["receipt"]["input"]["subject"]["cardId"] = json!("foreign-card"),
        7 => payload["receipt"]["input"]["subject"]["projectId"] = json!("foreign-project"),
        8 => payload["receipt"]["revision"] = json!(9),
        9 => payload["receipt"]["sourceRevision"]["epochId"] = json!("source-review"),
        10 => {
            payload["receipt"]["input"]["subject"]["sourceCapture"]["manifestDigest"] =
                json!(super::hash(b"other capture"));
        }
        11 => {
            payload["receipt"]["input"]["subject"]["genesisReviewCommandId"] =
                json!("foreign-review");
        }
        12 => payload["receipt"]["input"]["subject"]["nativeTitle"] = json!("Original title"),
        13 => payload["receipt"]["input"]["reason"] = json!(" "),
        14 => payload["receipt"]["returnedAt"] = json!("not-a-date"),
        15 => payload["receipt"]["input"]["subject"]["mode"] = json!("restoreOrigin"),
        16 => {
            payload["receipt"]["input"]["route"] =
                json!({"adapterId":"local-install","command":["unsafe"]});
        }
        17 => payload["sourceReview"]["input"]["decision"] = json!("reject"),
        _ => {
            payload["receipt"]["input"]["subject"]["expectedSourceEpoch"]["subjectDigest"] =
                json!(super::hash(b"foreign epoch"));
        }
    }
    if !matches!(change, 4 | 15 | 16) {
        let mut receipt: Receipt =
            serde_json::from_value(payload["receipt"].clone()).expect("typed receipt");
        seal(&mut receipt)?;
        payload["receipt"] = serde_json::to_value(receipt)?;
    }
    let raw = serde_json::to_string(&payload)?;
    row.payload_byte_length = raw.len() as u64;
    row.payload_digest = Some(super::hash(raw.as_bytes()));
    row.payload_json = Some(raw);
    row.identity_digest = identity(row)?;
    Ok(())
}
#[test]
fn source_return_rejects_resealed_downgrades_private_adapter_and_foreign_lineage() -> Result<()> {
    for change in 0..19 {
        let mut changed = bundle(1, false, false)?;
        match change {
            0 => changed.schema_version = 12,
            1 => {
                changed
                    .intent
                    .cli_adoption_history
                    .as_mut()
                    .expect("history")
                    .schema_version = "legioncode-cli-adoption-history/v7".into();
            }
            2 => changed
                .intent
                .cli_adoption_history
                .as_mut()
                .expect("history")
                .records
                .retain(|r| r.kind != Kind::SourceRevisionReturn),
            _ => mutate(&mut changed, change)?,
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
    let payload = envelope(false)?;
    let receipt: Receipt = serde_json::from_value(payload["receipt"].clone())?;
    conn.execute("INSERT INTO workflow_board_cli_source_returns(command_id,card_id,actor_session,receipt_json) VALUES(?1,'source-card','private-return-session',?2)",rusqlite::params![receipt.input.command_id,serde_json::to_string(&receipt)?])?;
    Ok(())
}
