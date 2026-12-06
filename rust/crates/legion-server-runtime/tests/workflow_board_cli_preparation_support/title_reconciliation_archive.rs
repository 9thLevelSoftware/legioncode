use super::TestResult;
use legion_contracts::workflow_board::{
    WorkflowBoardCliTitleReconciliationReceipt as Receipt, product::ProductTargetAction,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    SqliteStore,
    product_target_repo::{
        ProductTargetCommand, apply_product_command, export_product_intent, restore_product_intent,
    },
    workflow_board_repo::decision_delegation::DecisionPrincipal,
};
use serde_json::{Value, json};
fn export(
    orchestrator: &Orchestrator,
    receipt: &Receipt,
    actor: DecisionPrincipal<'_>,
) -> Result<legion_persistence::product_target_repo::ProductIntentBundle, Box<dyn std::error::Error>>
{
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    apply_product_command(
        &conn,
        &ProductTargetCommand {
            command_id: "title-archive-product".into(),
            project_id: receipt.subject.project_id.to_string(),
            actor_id: actor.subject.into(),
            session_id: actor.session.into(),
            expected_revision: 0,
            expected_baseline_id: None,
            action: ProductTargetAction::SaveDraft {
                target: serde_json::from_value(
                    json!({"title":"Source title history","purpose":"Retain exact accepted source edits","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"title","title":"Title","outcome":"Retain explicit accepted title"}],"journeys":[],"requirements":[]}),
                )?,
            },
        },
        "2026-11-29T00:00:00Z",
    )?;
    Ok(
        export_product_intent(&conn, receipt.subject.project_id.as_str())?
            .ok_or("portable intent")?,
    )
}
pub(super) fn prove(
    orchestrator: &Orchestrator,
    receipt: &Receipt,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let bundle = export(orchestrator, receipt, actor)?;
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 11);
    let history = &value["intent"]["cliAdoptionHistory"];
    assert_eq!(
        history["schemaVersion"],
        "legioncode-cli-adoption-history/v6"
    );
    let rows: Vec<_> = history["records"]
        .as_array()
        .ok_or("rows")?
        .iter()
        .filter(|row| row["kind"] == "sourceTitleReconciliation")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["recordId"], receipt.command_id);
    let payload: Value = serde_json::from_str(rows[0]["payloadJson"].as_str().ok_or("receipt")?)?;
    assert_eq!(payload, serde_json::to_value(receipt)?);
    for forbidden in [
        "acceptedBySession",
        "accepted_by_session",
        "ownerToken",
        "credential",
        "sourceFilesystemBytes",
    ] {
        assert!(
            !rows[0]["payloadJson"]
                .as_str()
                .ok_or("payload")?
                .contains(forbidden)
        );
    }
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("cold-title.sqlite");
    {
        let cold = SqliteStore::open(&path)?;
        restore_product_intent(cold.connection(), "cold-project", &bundle)?;
        cold.close()?;
    }
    let cold = SqliteStore::open(&path)?;
    let reexport = serde_json::to_value(
        export_product_intent(cold.connection(), "cold-project")?.ok_or("reexport")?,
    )?;
    assert_eq!(reexport["schemaVersion"], 11);
    assert_eq!(reexport["intent"]["cliAdoptionHistory"], *history);
    for table in [
        "workflow_board_cli_title_reconciliations",
        "workflow_board_cards",
        "workflow_board_cli_imports",
        "workflow_board_approvals",
        "workflow_board_planned_check_claims",
        "auth_sessions",
        "orchestration_v2_effect_outbox",
    ] {
        let count: u64 =
            cold.connection()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
        assert_eq!(count, 0, "passive restore activated {table}");
    }
    println!(
        "CLI_TITLE_ARCHIVE nativeReceipt={} version=11 history=v6 coldReexportExact=true restoredAuthority=none",
        receipt.command_id
    );
    cold.close()?;
    Ok(())
}
