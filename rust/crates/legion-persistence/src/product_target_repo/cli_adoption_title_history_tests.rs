use super::super::{ProductIntentBundle, bundle_checksum};
use super::{HistoricalRow, Kind, Result, Unavailable, commitment, identity, output_tests, tests};
use crate::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliTitleReconciliation as Subject,
    WorkflowBoardCliTitleReconciliationReceipt as Receipt,
};
use serde_json::json;
pub(super) fn receipt() -> Receipt {
    let mut subject: Subject = serde_json::from_value(json!({"schemaVersion":1,"projectId":"source","cardId":"source-card","expectedRevision":1,
        "expectedSpecDigest":format!("sha256:{}","1".repeat(64)),"importedSourceDigest":format!("sha256:{}","2".repeat(64)),"currentSourceDigest":format!("sha256:{}","3".repeat(64)),
        "sourceSpecId":"source-spec","sourceSpecPath":".legion-cli/specs/source-spec/SPEC.md","sourceSpecDigest":format!("sha256:{}","4".repeat(64)),"originalTitle":"Original title","currentNativeTitle":"Original title","proposedTitle":"Explicit revised title","subjectDigest":""})).expect("subject");
    subject.subject_digest =
        crate::workflow_board_repo::cli_source_reconciliation::subject_digest(&subject)
            .expect("digest");
    Receipt {
        command_id: "accepted-title".into(),
        subject,
        revision: 2,
        spec_digest: format!("sha256:{}", "5".repeat(64)),
        accepted_by: "original-human".into(),
        accepted_at: "2026-11-29T00:00:00Z".into(),
    }
}
pub(super) fn seed(conn: &rusqlite::Connection) -> Result<()> {
    let receipt = receipt();
    conn.execute("INSERT INTO workflow_board_cli_title_reconciliations(command_id,card_id,accepted_revision,accepted_by_session,receipt_json) VALUES(?1,'source-card',?2,'private-title-session',?3)", rusqlite::params![receipt.command_id,receipt.revision,serde_json::to_string(&receipt)?])?;
    Ok(())
}

pub(super) fn bundle(mixed: u8, unavailable: bool) -> Result<ProductIntentBundle> {
    let mut bundle = if mixed > 0 {
        output_tests::output_bundle(true)?
    } else {
        let source = SqliteStore::open_in_memory().expect("source");
        tests::product(source.connection())?;
        tests::source(source.connection())?;
        export_product_intent(source.connection(), "source")?.expect("intent")
    };
    let raw = serde_json::to_string(&receipt())?;
    let mut row = HistoricalRow {
        source_project_id: "source".into(),
        card_id: "source-card".into(),
        kind: Kind::SourceTitleReconciliation,
        record_id: "accepted-title".into(),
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
    if mixed == 2 {
        history
            .records
            .retain(|row| row.kind != Kind::VerificationOutputReceipt);
        history.unavailable_record_count -= 1;
    }
    history.records.push(row);
    history.unavailable_record_count += u64::from(unavailable);
    history.omitted_record_count = 2;
    history.omitted_digest = Some(super::hash(
        b"two explicitly unavailable original identities",
    ));
    history.schema_version = "legioncode-cli-adoption-history/v6".into();
    history.digest = commitment(history)?;
    bundle.schema_version = 11;
    bundle.checksum = bundle_checksum(11, &bundle.intent)?;
    Ok(bundle)
}
#[test]
fn accepted_title_v11_cold_and_mixed_v10_histories_preserve_omissions_without_authority()
-> Result<()> {
    for mixed in 0..3 {
        for unavailable in [false, true] {
            let original = bundle(mixed, unavailable)?;
            let directory = tempfile::tempdir().expect("cold");
            let path = directory.path().join("restored.sqlite");
            {
                let destination = SqliteStore::open(&path).expect("destination");
                restore_product_intent(destination.connection(), "destination", &original)?;
            }
            let cold = SqliteStore::open(&path).expect("reopen");
            let exported =
                export_product_intent(cold.connection(), "destination")?.expect("reexport");
            assert_eq!(exported.schema_version, 11);
            assert_eq!(
                serde_json::to_value(&exported.intent.cli_adoption_history)?,
                serde_json::to_value(&original.intent.cli_adoption_history)?
            );
            assert_eq!(
                serde_json::to_value(&exported.intent.release_evidence)?,
                serde_json::to_value(&original.intent.release_evidence)?
            );
            tests::no_live_authority(cold.connection())?;
            let live: u64 = cold.connection().query_row(
                "SELECT count(*) FROM workflow_board_cli_title_reconciliations",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(live, 0);
        }
    }
    Ok(())
}
#[test]
fn accepted_title_rejects_resealed_downgrades_private_fields_and_foreign_or_inexact_subjects()
-> Result<()> {
    let original = bundle(1, false)?;
    for change in 0..7 {
        let mut changed = original.clone();
        let history = changed
            .intent
            .cli_adoption_history
            .as_mut()
            .expect("history");
        match change {
            0 => changed.schema_version = 10,
            1 => history.schema_version = "legioncode-cli-adoption-history/v5".into(),
            2 => history
                .records
                .retain(|row| row.kind != Kind::SourceTitleReconciliation),
            _ => {
                let row = history
                    .records
                    .iter_mut()
                    .find(|row| row.kind == Kind::SourceTitleReconciliation)
                    .expect("title");
                let mut payload: serde_json::Value =
                    serde_json::from_str(row.payload_json.as_ref().expect("payload"))?;
                match change {
                    3 => payload["acceptedBySession"] = json!("private-session"),
                    4 => payload["subject"]["cardId"] = json!("foreign-card"),
                    5 => payload["revision"] = json!(3),
                    _ => payload["subject"]["proposedTitle"] = json!("Original title"),
                }
                if change != 3 {
                    let mut subject: Subject = serde_json::from_value(payload["subject"].clone())?;
                    subject.subject_digest =
                        crate::workflow_board_repo::cli_source_reconciliation::subject_digest(
                            &subject,
                        )
                        .expect("rehash");
                    payload["subject"] = serde_json::to_value(subject)?;
                }
                let raw = serde_json::to_string(&payload)?;
                row.payload_byte_length = raw.len() as u64;
                row.payload_digest = Some(super::hash(raw.as_bytes()));
                row.payload_json = Some(raw);
                row.identity_digest = identity(row)?;
            }
        }
        history.digest = commitment(history)?;
        changed.checksum =
            super::super::canonical_digest(&(changed.schema_version, &changed.intent))?;
        let destination = SqliteStore::open_in_memory().expect("destination");
        assert!(restore_product_intent(destination.connection(), "destination", &changed).is_err());
        tests::no_live_authority(destination.connection())?;
    }
    Ok(())
}
