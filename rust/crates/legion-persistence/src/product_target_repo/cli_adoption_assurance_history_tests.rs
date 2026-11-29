use super::*;

pub(in crate::product_target_repo::portability::cli_adoption_history) fn assurance_rows(
    conn: &Connection,
) -> Result<()> {
    let digest = hash(b"assurance binding");
    let subject = json!({"sourceDigest":hash(b"source"),"assuranceManifestDigest":hash(b"assurance"),
        "specManifestDigest":hash(b"Spec"),"sourcePlanPath":".legion-cli/workflow/assurance-plan.yaml",
        "sourcePlanSha256":hash(b"original plan"),"sourceMethodKey":"assurance/1","sourceMethodSha256":hash(b"method"),
        "criterionId":"AC-1","methodId":"json","validatorId":"validator","assetEntryId":"local-json","assetEntryDigest":"a".repeat(64)});
    let binding = json!({"bindingDigest":digest,"input":{"expectedRevision":5,"subject":subject},
        "recordedBy":"human","recordedBySession":"DO-NOT-EXPORT-SESSION","recordedAt":"now"});
    conn.execute("INSERT INTO workflow_board_component_assurance_bindings VALUES(?1,'source-card','bind',?2)",params![digest,binding.to_string()])?;
    conn.execute(
        "INSERT INTO workflow_board_component_assurance_heads VALUES('source-card',?1)",
        [&digest],
    )?;
    let subject = json!({"bindingDigest":digest,"planApprovalId":"approval","nativePlanDigest":hash(b"Plan"),
        "cardRevision":6,"methodEpoch":"selection","checkoutDigest":hash(b"checkout"),"packetDigest":hash(b"packet"),"sourceSnapshotDigest":hash(b"snapshot")});
    for (id, phase) in [("completed", "settled"), ("unobserved", "claimed")] {
        let receipt = json!({"input":{"subject":subject},"outcome":{"result":"passed","evidenceDigest":hash(b"output"),"note":"DO-NOT-EXPORT-DIAGNOSTIC"},
            "recordedBy":"human","recordedBySession":"DO-NOT-EXPORT-SESSION","claimedAt":"then","settledAt":"now"});
        conn.execute("INSERT INTO workflow_board_component_assurance_claims VALUES(?1,?1,'source-card',?2,?3,?4,'DO-NOT-EXPORT-OWNER-HASH',?5)",
            params![id,digest,format!("checkout-{id}"),phase,receipt.to_string()])?;
    }
    Ok(())
}

#[test]
fn native_component_history_v8_cold_restore_is_exact_and_passive() -> Result<()> {
    let source_db = SqliteStore::open_in_memory().expect("source");
    let conn = source_db.connection();
    product(conn)?;
    source(conn)?;
    assurance_rows(conn)?;
    let bundle = export_product_intent(conn, "source")?.expect("bundle");
    assert_eq!(bundle.schema_version, 8);
    let history = bundle
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("history");
    assert_eq!(history.schema_version, "legioncode-cli-adoption-history/v3");
    for kind in [
        Kind::ComponentAssuranceBinding,
        Kind::ComponentAssuranceReceipt,
    ] {
        assert_eq!(history.records.iter().filter(|r| r.kind == kind).count(), 1);
    }
    let encoded = serde_json::to_string(history)?;
    assert!(!encoded.contains("DO-NOT-EXPORT"));
    assert!(!encoded.contains("unobserved"));
    let directory = tempfile::tempdir().expect("cold archive");
    let path = directory.path().join("cold.sqlite");
    {
        let target = SqliteStore::open(&path).expect("destination");
        restore_product_intent(target.connection(), "destination", &bundle)?;
        no_live_authority(target.connection())?;
    }
    let cold = SqliteStore::open(&path).expect("cold");
    let exported = export_product_intent(cold.connection(), "destination")?.expect("re-export");
    assert_eq!(exported.schema_version, 8);
    assert_eq!(
        serde_json::to_value(exported.intent.cli_adoption_history)?,
        serde_json::to_value(history)?
    );
    no_live_authority(cold.connection())?;
    reject_legacy_versions(&bundle)?;
    reject_extra_subject_fields(&bundle)?;
    Ok(())
}

fn reject_extra_subject_fields(bundle: &ProductIntentBundle) -> Result<()> {
    let mut modified = bundle.clone();
    let history = modified
        .intent
        .cli_adoption_history
        .as_mut()
        .expect("history");
    let row = history
        .records
        .iter_mut()
        .find(|r| r.kind == Kind::ComponentAssuranceBinding)
        .expect("binding");
    let mut payload: serde_json::Value =
        serde_json::from_str(row.payload_json.as_deref().expect("payload"))?;
    payload["subject"]["recordedBySession"] = json!("foreign-session");
    let raw = serde_json::to_string(&payload)?;
    row.payload_byte_length = raw.len() as u64;
    row.payload_digest = Some(hash(raw.as_bytes()));
    row.payload_json = Some(raw);
    row.identity_digest = super::super::identity(row)?;
    history.digest = commitment(history)?;
    modified.checksum = super::super::canonical_digest(&(8, &modified.intent))?;
    let target = SqliteStore::open_in_memory().expect("strict subject destination");
    assert!(restore_product_intent(target.connection(), "destination", &modified).is_err());
    no_live_authority(target.connection())?;
    Ok(())
}

fn reject_legacy_versions(bundle: &ProductIntentBundle) -> Result<()> {
    for (version, schema) in [
        (6, "legioncode-cli-adoption-history/v1"),
        (7, "legioncode-cli-adoption-history/v2"),
    ] {
        let mut mixed = bundle.clone();
        mixed.schema_version = version;
        let history = mixed.intent.cli_adoption_history.as_mut().expect("history");
        history.schema_version = schema.into();
        history.digest = commitment(history)?;
        mixed.checksum = super::super::canonical_digest(&(version, &mixed.intent))?;
        let target = SqliteStore::open_in_memory().expect("reject destination");
        assert!(restore_product_intent(target.connection(), "destination", &mixed).is_err());
        no_live_authority(target.connection())?;
        assert_eq!(
            target.connection().query_row(
                "SELECT count(*) FROM product_target_state",
                [],
                |r| r.get::<_, u64>(0)
            )?,
            0
        );
    }
    Ok(())
}
