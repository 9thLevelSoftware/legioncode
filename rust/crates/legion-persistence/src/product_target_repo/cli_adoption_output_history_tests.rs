use super::super::{ProductIntentBundle, bundle_checksum};
use super::{HistoricalRow, Kind, Result, Unavailable, commitment, identity, set_tests, tests};
use crate::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};

pub(super) fn output_bundle(mixed: bool) -> Result<ProductIntentBundle> {
    let directory = tempfile::tempdir().expect("source fixture");
    let source = SqliteStore::open_in_memory().expect("source");
    if mixed {
        super::super::integration_ref_history_tests::source(source.connection(), directory.path())?;
        set_tests::seed(source.connection())?;
    } else {
        tests::product(source.connection())?;
        tests::source(source.connection())?;
    }
    let mut bundle =
        export_product_intent(source.connection(), "source")?.expect("original intent");
    let history = bundle
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    let mut row = HistoricalRow {
        source_project_id: "source".into(),
        card_id: "source-card".into(),
        kind: Kind::VerificationOutputReceipt,
        record_id: "unavailable-original-output".into(),
        payload_byte_length: super::MAX_ROW_BYTES as u64 + 1,
        payload_digest: None,
        payload_json: None,
        unavailable_reason: Some(Unavailable::RecordPayloadTooLarge),
        identity_digest: String::new(),
    };
    row.identity_digest = identity(&row)?;
    history.records.push(row);
    history.unavailable_record_count += 1;
    history.schema_version = "legioncode-cli-adoption-history/v5".into();
    history.digest = commitment(history)?;
    bundle.schema_version = 10;
    bundle.checksum = bundle_checksum(10, &bundle.intent)?;
    Ok(bundle)
}

#[test]
fn verification_output_v10_cold_unavailable_and_mixed_v9_histories_remain_passive() -> Result<()> {
    for mixed in [false, true] {
        let bundle = output_bundle(mixed)?;
        let directory = tempfile::tempdir().expect("cold fixture");
        let path = directory.path().join("restored.sqlite");
        {
            let destination = SqliteStore::open(&path).expect("destination");
            restore_product_intent(destination.connection(), "destination", &bundle)?;
            tests::no_live_authority(destination.connection())?;
        }
        let cold = SqliteStore::open(&path).expect("cold reopen");
        let restored = export_product_intent(cold.connection(), "destination")?.expect("reexport");
        assert_eq!(restored.schema_version, 10);
        assert_eq!(
            serde_json::to_value(&restored.intent.cli_adoption_history)?,
            serde_json::to_value(&bundle.intent.cli_adoption_history)?
        );
        assert_eq!(
            serde_json::to_value(&restored.intent.release_evidence)?,
            serde_json::to_value(&bundle.intent.release_evidence)?
        );
        for table in [
            "workflow_board_planned_check_claims",
            "workflow_board_verification_output_receipts",
            "product_integration_ref_journal",
        ] {
            assert_eq!(
                cold.connection().query_row(
                    &format!("SELECT COUNT(*) FROM {table}"),
                    [],
                    |row| row.get::<_, u64>(0)
                )?,
                0
            );
        }
    }
    Ok(())
}

#[test]
fn verification_output_refuses_rechecksummed_downgrades_and_missing_class() -> Result<()> {
    let original = output_bundle(true)?;
    for (outer, nested, remove) in [
        (9, "legioncode-cli-adoption-history/v5", false),
        (10, "legioncode-cli-adoption-history/v4", false),
        (9, "legioncode-cli-adoption-history/v4", false),
        (10, "legioncode-cli-adoption-history/v5", true),
    ] {
        let mut changed = original.clone();
        changed.schema_version = outer;
        let history = changed
            .intent
            .cli_adoption_history
            .as_mut()
            .expect("history");
        history.schema_version = nested.into();
        if remove {
            history
                .records
                .retain(|row| row.kind != Kind::VerificationOutputReceipt);
            history.unavailable_record_count -= 1;
        }
        history.digest = commitment(history)?;
        changed.checksum = super::super::canonical_digest(&(outer, &changed.intent))?;
        let destination = SqliteStore::open_in_memory().expect("reject destination");
        assert!(restore_product_intent(destination.connection(), "destination", &changed).is_err());
        tests::no_live_authority(destination.connection())?;
    }
    Ok(())
}
