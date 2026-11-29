use legion_contracts::{ids::WorkflowCardId, workflow_board::VerificationOutputReceipt};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};
use serde_json::Value;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn assert_generated(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
    receipt: &VerificationOutputReceipt,
) -> Result {
    let bundle = super::export_fixture(orchestrator, card)?;
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 10);
    let history = &value["intent"]["cliAdoptionHistory"];
    assert_eq!(
        history["schemaVersion"],
        "legioncode-cli-adoption-history/v5"
    );
    let rows = history["records"]
        .as_array()
        .ok_or("historical rows")?
        .iter()
        .filter(|row| row["kind"] == "verificationOutputReceipt")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    let matching = rows
        .iter()
        .find(|row| row["recordId"] == receipt.input.receipt_id)
        .ok_or("generated receipt")?;
    let payload: Value =
        serde_json::from_str(matching["payloadJson"].as_str().ok_or("receipt payload")?)?;
    assert_eq!(payload["receipt"], serde_json::to_value(receipt)?);
    assert_eq!(
        payload["endedClaim"]["record_digest"],
        receipt.claim_record_digest
    );
    assert_eq!(payload["endedClaim"]["settlement"]["state"], "ended");
    for row in &rows {
        let raw = row["payloadJson"].as_str().ok_or("native payload")?;
        for forbidden in [
            "\"ownerToken\"",
            "\"owner_token_digest\"",
            "\"environment\"",
            "\"root\"",
            "\"argv\"",
            "\"stdout\"",
            "\"content\"",
        ] {
            assert!(!raw.contains(forbidden), "{forbidden}");
        }
    }
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("cold-native-output.sqlite");
    {
        let target = SqliteStore::open(&path)?;
        restore_product_intent(target.connection(), "destination", &bundle)?;
        passive(target.connection())?;
    }
    let cold = SqliteStore::open(&path)?;
    passive(cold.connection())?;
    let exported =
        export_product_intent(cold.connection(), "destination")?.ok_or("cold output reexport")?;
    let exported = serde_json::to_value(exported)?;
    assert_eq!(exported["schemaVersion"], 10);
    assert_eq!(exported["intent"]["cliAdoptionHistory"], *history);
    eprintln!(
        "NATIVE_OUTPUT_ARCHIVE_PROOF receipt={} receiptDigest={} endedClaim={} rows=2 portableVersion=10 coldReexportExact=true restoredAuthority=none; sealed output bytes and process credentials excluded",
        receipt.input.receipt_id, receipt.receipt_digest, receipt.input.claim_id
    );
    Ok(())
}
fn passive(conn: &rusqlite::Connection) -> Result {
    super::assert_passive(conn)?;
    for table in [
        "workflow_board_planned_check_claims",
        "workflow_board_verification_output_receipts",
        "workflow_board_check_receipts",
        "orchestration_v2_effect_outbox",
    ] {
        assert_eq!(
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row
                .get::<_, u64>(0))?,
            0,
            "{table}"
        );
    }
    Ok(())
}
