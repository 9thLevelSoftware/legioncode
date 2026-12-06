use super::super::{ProductIntentBundle, canonical_digest};
use super::{Connection, Kind, Result, commitment, hash, identity, tests};
use crate::{
    product_target_repo::{export_product_intent, restore_product_intent},
    sqlite::SqliteStore,
};
use rusqlite::params;
use serde_json::{Value, json};
pub(super) fn seed(conn: &Connection) -> Result<()> {
    tests::source(conn)?;
    tests::assurance::assurance_rows(conn)?;
    let first: String = conn.query_row(
        "SELECT record_json FROM workflow_board_component_assurance_bindings LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    let first: Value = serde_json::from_str(&first)?;
    let mut second = first.clone();
    let digest = hash(b"second assurance");
    second["bindingDigest"] = json!(digest);
    second["input"]["subject"]["criterionId"] = json!("AC-2");
    second["input"]["subject"]["validatorId"] = json!("validator-2");
    second["input"]["subject"]["methodId"] = json!("json-2");
    conn.execute("INSERT INTO workflow_board_component_assurance_bindings VALUES(?1,'source-card','second-binding',?2)",params![digest,second.to_string()])?;
    let set = hash(b"ordered set");
    let subjects = json!([first["input"]["subject"], second["input"]["subject"]]);
    let raw = json!({"input":{"subjects":subjects,"expectedRevision":5},"recordedBy":"human","recordedBySession":"DO-NOT-EXPORT-SET-SESSION","recordedAt":"now"});
    conn.execute("INSERT INTO workflow_board_component_assurance_sets VALUES(?1,'source-card','set-command',?2)",params![set,raw.to_string()])?;
    for (ordinal, binding, criterion, validator) in [
        (
            0,
            first["bindingDigest"].as_str().expect("first"),
            "AC-1",
            "validator",
        ),
        (1, digest.as_str(), "AC-2", "validator-2"),
    ] {
        conn.execute(
            "INSERT INTO workflow_board_component_assurance_set_members VALUES(?1,?2,?3,?4,?5)",
            params![set, ordinal, binding, criterion, validator],
        )?;
    }
    Ok(())
}
#[test]
fn ordered_assurance_set_v9_cold_history_is_passive_and_cannot_downgrade() -> Result<()> {
    let db = SqliteStore::open_in_memory().expect("source");
    tests::product(db.connection())?;
    seed(db.connection())?;
    let bundle = export_product_intent(db.connection(), "source")?.expect("set archive");
    assert_eq!(bundle.schema_version, 9);
    assert_eq!(
        bundle
            .intent
            .cli_adoption_history
            .as_ref()
            .expect("history")
            .schema_version,
        "legioncode-cli-adoption-history/v4"
    );
    cold(&bundle)?;
    let mut wrong = bundle.clone();
    wrong.schema_version = 8;
    wrong.checksum = canonical_digest(&(8, &wrong.intent))?;
    rejects(&wrong)?;
    let mut wrong = bundle.clone();
    wrong.intent.cli_adoption_history = None;
    wrong.checksum = canonical_digest(&(9, &wrong.intent))?;
    rejects(&wrong)?;
    let mut wrong = bundle.clone();
    let history = wrong.intent.cli_adoption_history.as_mut().expect("history");
    let row = history
        .records
        .iter_mut()
        .find(|row| row.kind == Kind::ComponentAssuranceSet)
        .expect("set row");
    let mut payload: Value = serde_json::from_str(row.payload_json.as_deref().expect("payload"))?;
    payload["members"][1]["ordinal"] = json!(0);
    let raw = serde_json::to_string(&payload)?;
    row.payload_byte_length = raw.len() as u64;
    row.payload_digest = Some(hash(raw.as_bytes()));
    row.payload_json = Some(raw);
    row.identity_digest = identity(row)?;
    history.digest = commitment(history)?;
    wrong.checksum = canonical_digest(&(9, &wrong.intent))?;
    rejects(&wrong)?;
    Ok(())
}
#[test]
fn v9_round_trip_retains_both_integration_and_ordered_assurance_histories() -> Result<()> {
    let directory = tempfile::tempdir().expect("fixture root");
    let db = SqliteStore::open_in_memory().expect("source");
    super::super::integration_ref_history_tests::source(db.connection(), directory.path())?;
    seed(db.connection())?;
    let bundle = export_product_intent(db.connection(), "source")?.expect("combined archive");
    assert_eq!(bundle.schema_version, 9);
    assert!(
        bundle
            .intent
            .release_evidence
            .as_ref()
            .is_some_and(crate::product_release_repo::portability::PortableReleaseEvidence::has_integration_ref_history)
    );
    cold(&bundle)?;
    for strip_cli in [false, true] {
        let mut changed = bundle.clone();
        if strip_cli {
            changed.intent.cli_adoption_history = None;
        } else {
            let mut release =
                serde_json::to_value(changed.intent.release_evidence.as_ref().expect("release"))?;
            release
                .as_object_mut()
                .expect("object")
                .remove("integrationRefHistory");
            changed.intent.release_evidence = Some(serde_json::from_value(release)?);
        }
        rejects(&changed)?;
    }
    Ok(())
}
fn rejects(bundle: &ProductIntentBundle) -> Result<()> {
    let destination = SqliteStore::open_in_memory().expect("reject target");
    assert!(restore_product_intent(destination.connection(), "destination", bundle).is_err());
    tests::no_live_authority(destination.connection())?;
    Ok(())
}
fn cold(bundle: &ProductIntentBundle) -> Result<()> {
    let bytes = serde_json::to_string(bundle)?;
    assert!(!bytes.contains("DO-NOT-EXPORT"));
    let directory = tempfile::tempdir().expect("cold destination");
    let path = directory.path().join("cold.sqlite");
    {
        let target = SqliteStore::open(&path).expect("destination");
        restore_product_intent(target.connection(), "destination", bundle)?;
        tests::no_live_authority(target.connection())?;
    }
    let target = SqliteStore::open(&path).expect("cold");
    let exported = export_product_intent(target.connection(), "destination")?.expect("reexport");
    assert_eq!(exported.schema_version, 9);
    assert_eq!(
        serde_json::to_value(&exported.intent.cli_adoption_history)?,
        serde_json::to_value(&bundle.intent.cli_adoption_history)?
    );
    assert_eq!(
        serde_json::to_value(&exported.intent.release_evidence)?,
        serde_json::to_value(&bundle.intent.release_evidence)?
    );
    for table in [
        "workflow_board_component_assurance_sets",
        "workflow_board_component_assurance_set_heads",
        "workflow_board_component_assurance_set_members",
        "product_integration_ref_journal",
    ] {
        assert_eq!(
            target
                .connection()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                    .get::<_, u64>(0))?,
            0,
            "{table}"
        );
    }
    Ok(())
}
