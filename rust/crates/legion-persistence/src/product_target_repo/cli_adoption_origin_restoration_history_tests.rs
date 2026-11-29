use super::{HistoricalRow, Result, commitment, identity, source_review_tests, tests};
use crate::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};
use legion_contracts::workflow_board::WorkflowBoardCliOriginalSourceRestorationReceipt as Receipt;
use serde_json::json;
fn hash(value: &impl serde::Serialize) -> Result<String> {
    Ok(super::hash(&serde_json::to_vec(value)?))
}
fn receipt() -> Result<Receipt> {
    let review = source_review_tests::receipt(false)?;
    let proof = &review.input.proposal.proof;
    let mut receipt: Receipt = serde_json::from_value(
        json!({"input":{"commandId":"restore-original","subject":{"schemaVersion":1,"projectId":"source","cardId":"source-card","expectedRevision":7,"expectedSpecDigest":proof.spec_digest,"expectedSourceEpoch":review.source_revision,"genesisReviewCommandId":review.input.command_id,"originalNativeSpecDigest":proof.receipt.subject.expected_spec_digest,"originalCapture":proof.original_capture,"originalSourceSpec":{"path":proof.receipt.subject.source_spec_path,"digest":proof.original_spec_digest},"originalTitle":proof.receipt.subject.original_title,"currentNativeTitle":proof.receipt.subject.proposed_title,"subjectDigest":""},"reason":"Restore captured original source explicitly"},"revision":8,"specDigest":super::hash(b"restored native spec"),"sourceRevision":{"epochId":"restore-original","subjectDigest":"","sourceDigest":proof.original_capture.source_digest},"restoredBy":"original-human","restoredAt":"2026-11-29T00:00:03Z","receiptDigest":""}),
    )?;
    seal(&mut receipt)?;
    Ok(receipt)
}
fn seal(receipt: &mut Receipt) -> Result<()> {
    receipt.input.subject.subject_digest =
        crate::workflow_board_repo::cli_original_source_restoration::subject_digest(
            &receipt.input.subject,
        )
        .expect("subject");
    receipt.source_revision.subject_digest = hash(&receipt.input)?;
    receipt.receipt_digest.clear();
    receipt.receipt_digest = hash(receipt)?;
    Ok(())
}
fn bundle() -> Result<super::super::ProductIntentBundle> {
    let mut bundle = source_review_tests::bundle(1, false, false)?;
    let raw = serde_json::to_string(
        &json!({"receipt":receipt()?,"sourceReview":source_review_tests::receipt(false)?}),
    )?;
    let mut row: HistoricalRow = serde_json::from_value(
        json!({"sourceProjectId":"source","cardId":"source-card","kind":"originalSourceRestoration","recordId":"restore-original","payloadByteLength":raw.len(),"payloadDigest":super::hash(raw.as_bytes()),"payloadJson":raw,"identityDigest":""}),
    )?;
    row.identity_digest = identity(&row)?;
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    history.records.push(row);
    history.schema_version = "legioncode-cli-adoption-history/v9".into();
    history.digest = commitment(history)?;
    bundle.schema_version = 14;
    bundle.checksum = super::super::bundle_checksum(14, &bundle.intent)?;
    Ok(bundle)
}
#[test]
fn original_source_restoration_v14_cold_history_is_exact_and_passive() -> Result<()> {
    let original = bundle()?;
    let temp = tempfile::tempdir().expect("cold");
    let path = temp.path().join("cold.sqlite");
    {
        let dest = SqliteStore::open(&path).expect("destination");
        restore_product_intent(dest.connection(), "destination", &original)?;
        dest.close().expect("close");
    }
    let dest = SqliteStore::open(&path).expect("reopen");
    let actual = export_product_intent(dest.connection(), "destination")?.expect("export");
    assert_eq!(actual.schema_version, 14);
    assert_eq!(
        serde_json::to_value(actual.intent.cli_adoption_history)?,
        serde_json::to_value(original.intent.cli_adoption_history)?
    );
    tests::no_live_authority(dest.connection())?;
    for table in [
        "workflow_board_cli_origin_restorations",
        "workflow_board_cli_source_custody_events",
    ] {
        let count: u64 =
            dest.connection()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(count, 0);
    }
    Ok(())
}

fn append_return(bundle: &mut super::super::ProductIntentBundle, restored: bool) -> Result<()> {
    let restoration = receipt()?;
    let review = source_review_tests::receipt(false)?;
    let mut returned: legion_contracts::workflow_board::WorkflowBoardCliSourceReturnReceipt =
        serde_json::from_value(
            json!({"input":{"commandId":"after-restoration","subject":{"schemaVersion":1,"projectId":"source","cardId":"source-card","expectedRevision":9,"expectedSpecDigest":restoration.spec_digest,"expectedSourceEpoch":restoration.source_revision,"genesisReviewCommandId":review.input.command_id,"sourceCapture":restoration.input.subject.original_capture,"nativeTitle":restoration.input.subject.original_title,"subjectDigest":""},"reason":"Reopen exact restored source"},"revision":10,"specDigest":restoration.spec_digest,"sourceRevision":{"epochId":"after-restoration","subjectDigest":"","sourceDigest":restoration.source_revision.source_digest},"returnedBy":"public-human","returnedAt":"2026-11-29T00:00:04Z","receiptDigest":""}),
        )?;
    returned.input.subject.subject_digest =
        crate::workflow_board_repo::cli_source_return::subject_digest(&returned.input.subject)
            .expect("subject");
    returned.source_revision.subject_digest = hash(&returned.input)?;
    returned.receipt_digest = hash(&returned)?;
    let mut payload = json!({"receipt":returned,"sourceReview":review});
    if restored {
        payload["originalSourceRestoration"] = serde_json::to_value(restoration)?;
    }
    let raw = serde_json::to_string(&payload)?;
    let mut row: HistoricalRow = serde_json::from_value(
        json!({"sourceProjectId":"source","cardId":"source-card","kind":"sourceRevisionReturn","recordId":"after-restoration","payloadByteLength":raw.len(),"payloadDigest":super::hash(raw.as_bytes()),"payloadJson":raw,"identityDigest":""}),
    )?;
    row.identity_digest = identity(&row)?;
    bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history")
        .records
        .push(row);
    Ok(())
}
fn reseal(bundle: &mut super::super::ProductIntentBundle) -> Result<()> {
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    history.digest = commitment(history)?;
    bundle.checksum = super::super::canonical_digest(&(bundle.schema_version, &bundle.intent))?;
    Ok(())
}
fn mutate_receipt(value: &mut serde_json::Value, change: usize) {
    match change {
        4 => {
            value["receipt"]["input"]["subject"]["originalSourceSpec"]["path"] =
                json!("foreign/SPEC.md");
        }
        5 => {
            value["receipt"]["input"]["subject"]["originalNativeSpecDigest"] =
                json!(super::hash(b"foreign"));
        }
        6 => {
            value["receipt"]["input"]["subject"]["originalCapture"]["manifestDigest"] =
                json!(super::hash(b"foreign"));
        }
        7 => {
            value["receipt"]["input"]["subject"]["genesisReviewCommandId"] = json!("foreign");
        }
        8 => {
            value["receipt"]["input"]["subject"]["currentNativeTitle"] = json!("foreign");
        }
        9 => value["receipt"]["actorSession"] = json!("private"),
        10 => value["sourceReview"]["input"]["decision"] = json!("reject"),
        11 => value["receipt"]["restoredAt"] = json!("bad"),
        _ => {
            value["receipt"]["input"]["reason"] = json!("Different valid attribution reason");
        }
    }
}
#[test]
fn original_restoration_ancestry_and_downgrades_are_verified_atomically() -> Result<()> {
    for change in 0..13 {
        let mut changed = bundle()?;
        append_return(&mut changed, true)?;
        let history = changed
            .intent
            .cli_adoption_history
            .as_mut()
            .expect("history");
        match change {
            0 => changed.schema_version = 13,
            1 => history.schema_version = "legioncode-cli-adoption-history/v8".into(),
            2 => {
                history
                    .records
                    .retain(|r| r.kind != super::Kind::OriginalSourceRestoration);
            }
            3 => {
                history
                    .records
                    .retain(|r| r.kind != super::Kind::SourceRevisionReturn);
                for row in &mut history.records {
                    if row.kind == super::Kind::OriginalSourceRestoration {
                        row.payload_json = None;
                        row.payload_digest = None;
                        row.payload_byte_length = super::MAX_ROW_BYTES as u64 + 1;
                        row.unavailable_reason = Some(super::Unavailable::RecordPayloadTooLarge);
                        row.identity_digest = identity(row)?;
                    }
                }
                history.unavailable_record_count = history
                    .records
                    .iter()
                    .filter(|row| row.payload_json.is_none())
                    .count() as u64;
            }
            _ => {
                let row = history
                    .records
                    .iter_mut()
                    .find(|r| r.kind == super::Kind::OriginalSourceRestoration)
                    .expect("restoration");
                let mut value: serde_json::Value =
                    serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
                mutate_receipt(&mut value, change);
                if change != 9 {
                    let mut typed: Receipt = serde_json::from_value(value["receipt"].clone())?;
                    seal(&mut typed)?;
                    value["receipt"] = serde_json::to_value(typed)?;
                }
                let raw = serde_json::to_string(&value)?;
                row.payload_byte_length = raw.len() as u64;
                row.payload_digest = Some(super::hash(raw.as_bytes()));
                row.payload_json = Some(raw);
                row.identity_digest = identity(row)?;
            }
        }
        reseal(&mut changed)?;
        let dest = SqliteStore::open_in_memory().expect("destination");
        let result = restore_product_intent(dest.connection(), "destination", &changed);
        if matches!(change, 2 | 3) {
            result?;
        } else {
            assert!(result.is_err(), "accepted mutation {change}");
            assert!(export_product_intent(dest.connection(), "destination")?.is_none());
        }
        tests::no_live_authority(dest.connection())?;
    }
    let mut missing = bundle()?;
    append_return(&mut missing, false)?;
    reseal(&mut missing)?;
    let dest = SqliteStore::open_in_memory().expect("destination");
    assert!(restore_product_intent(dest.connection(), "destination", &missing).is_err());
    Ok(())
}
#[test]
fn native_restoration_and_following_return_capture_exclude_private_custody() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    let conn = source.connection();
    tests::product(conn)?;
    tests::source(conn)?;
    super::title_tests::seed(conn)?;
    source_review_tests::seed(conn)?;
    let restoration = receipt()?;
    conn.execute("INSERT INTO workflow_board_cli_origin_restorations(command_id,card_id,actor_session,receipt_json) VALUES(?1,'source-card','private-restoration-session',?2)",rusqlite::params![restoration.input.command_id,serde_json::to_string(&restoration)?])?;
    let mut fixture = bundle()?;
    append_return(&mut fixture, true)?;
    let row = fixture
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("history")
        .records
        .iter()
        .find(|r| r.kind == super::Kind::SourceRevisionReturn)
        .expect("return");
    let payload: serde_json::Value =
        serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
    conn.execute("INSERT INTO workflow_board_cli_source_returns(command_id,card_id,actor_session,receipt_json) VALUES('after-restoration','source-card','private-return-session',?1)",[serde_json::to_string(&payload["receipt"])?])?;
    assert!(
        export_product_intent(conn, "source").is_err(),
        "post-restoration return without committed event ancestry must be refused"
    );
    conn.execute("INSERT INTO workflow_board_cli_source_custody_events VALUES('source-card',1,'source-review','restoration',?1,?2)",rusqlite::params![restoration.input.command_id,restoration.receipt_digest])?;
    conn.execute("INSERT INTO workflow_board_cli_source_custody_events VALUES('source-card',2,'source-review','return','after-restoration',?1)",[payload["receipt"]["receiptDigest"].as_str().expect("digest")])?;
    let exported = export_product_intent(conn, "source")?.expect("export");
    assert_eq!(exported.schema_version, 14);
    let history = exported
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("history");
    let row = history
        .records
        .iter()
        .find(|r| r.kind == super::Kind::SourceRevisionReturn)
        .expect("captured return");
    let value: serde_json::Value =
        serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
    assert_eq!(
        value["originalSourceRestoration"],
        serde_json::to_value(restoration)?
    );
    let raw = serde_json::to_string(&exported)?;
    assert!(!raw.contains("private-restoration-session"));
    assert!(!raw.contains("private-return-session"));
    let dest = SqliteStore::open_in_memory().expect("destination");
    restore_product_intent(dest.connection(), "destination", &exported)?;
    tests::no_live_authority(dest.connection())?;
    Ok(())
}
