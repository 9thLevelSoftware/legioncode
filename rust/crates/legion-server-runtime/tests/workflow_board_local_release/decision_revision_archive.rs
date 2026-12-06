use super::{PROJECT, TestResult};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    SqliteStore,
    product_target_repo::{export_product_intent, restore_product_intent},
};

pub(super) fn prove(orchestrator: &Orchestrator) -> TestResult {
    let bundle = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        export_product_intent(&conn, PROJECT)?.ok_or("source intent")?
    };
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(
        value["schemaVersion"], 15,
        "real settled decision revisions must survive export"
    );
    let history = &value["intent"]["decisionProvenance"]["settledRevisions"];
    assert_eq!(history["recordCount"], 2);
    assert_ne!(
        history["records"][0]["baselineId"], value["intent"]["acceptedBaselineId"],
        "settled custody on an older native accepted baseline must remain portable"
    );
    for record in history["records"].as_array().ok_or("history rows")? {
        assert!(record.get("previousAnswer").is_none());
        assert!(record.get("proposedAnswer").is_none());
        assert!(record.get("reason").is_none());
        assert!(record.get("actorSession").is_none());
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("cold.sqlite");
    let destination = SqliteStore::open(&path)?;
    restore_product_intent(destination.connection(), "cold-destination", &bundle)?;
    for table in [
        "workflow_board_cards",
        "workflow_board_decisions",
        "workflow_board_decision_revision_proposals",
        "workflow_board_decision_revision_settlements",
        "product_requirement_decision_bindings",
    ] {
        let count: i64 = destination.connection().query_row(
            &format!("SELECT COUNT(*) FROM {table}"),
            [],
            |row| row.get(0),
        )?;
        assert_eq!(count, 0, "passive restore must not install {table}");
    }
    drop(destination);
    let destination = SqliteStore::open(path)?;
    let exported = export_product_intent(destination.connection(), "cold-destination")?
        .ok_or("cold re-export")?;
    assert_eq!(
        &serde_json::to_value(exported)?["intent"]["decisionProvenance"]["settledRevisions"],
        history
    );
    Ok(())
}
