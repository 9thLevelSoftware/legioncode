use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_orchestrator::Orchestrator;
use legion_persistence::product_target_repo::{
    ProductTargetCommand, apply_product_command, export_product_intent, get_product,
    restore_product_intent,
};
use legion_persistence::sqlite::SqliteStore;
use serde_json::json;
type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(super) fn assert_live_adoption_roundtrip(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
) -> TestResult {
    let bundle = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        let source =
            legion_persistence::workflow_board_repo::get_card_detail(&conn, card.as_str())?;
        let project = &source.card.project_id;
        let current = get_product(&conn, project)?;
        if current.accepted.is_none() && current.draft.is_none() {
            apply_product_command(
                &conn,
                &ProductTargetCommand {
                    project_id: project.clone(),
                    command_id: "archive-fixture-product".into(),
                    actor_id: "archive-reviewer".into(),
                    session_id: "archive-attribution".into(),
                    expected_revision: current.revision,
                    expected_baseline_id: None,
                    action: ProductTargetAction::SaveDraft {
                        target: serde_json::from_value(
                            json!({"title":"Archive fixture","purpose":"Retain adopted source intent","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"source","title":"Source","outcome":"Retain exact historical intent"}],"journeys":[],"requirements":[]}),
                        )?,
                    },
                },
                "2026-11-29T00:00:00Z",
            )?;
        }
        export_product_intent(&conn, project)?.ok_or("portable product intent")?
    };
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 6);
    let history = &value["intent"]["cliAdoptionHistory"];
    let records = history["records"].as_array().ok_or("adoption history")?;
    for kind in [
        "sourceProvenance",
        "nativeSubject",
        "mappingReceipt",
        "specConfirmation",
        "planConfirmation",
        "approvalBinding",
    ] {
        assert!(
            records
                .iter()
                .any(|record| record["kind"] == kind && record["cardId"] == card.as_str()),
            "real generated {kind} is retained"
        );
    }
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("adoption-history.sqlite");
    {
        let destination = SqliteStore::open(&path)?;
        let restored =
            restore_product_intent(destination.connection(), "portable-destination", &bundle)?;
        let summary = restored
            .cli_adoption_history_summary
            .ok_or("restored summary")?;
        assert!(summary.historical_only);
        assert_eq!(summary.restored_authority, "none");
        assert_eq!(json!(summary.digest), history["digest"]);
        assert_quarantined(destination.connection())?;
    }
    let cold = SqliteStore::open(&path)?;
    assert_quarantined(cold.connection())?;
    let exported =
        export_product_intent(cold.connection(), "portable-destination")?.ok_or("cold archive")?;
    assert_eq!(
        serde_json::to_value(exported)?["intent"]["cliAdoptionHistory"],
        *history
    );
    assert!(
        legion_persistence::workflow_board_repo::get_card_detail(cold.connection(), card.as_str())
            .is_err()
    );
    Ok(())
}
fn assert_quarantined(conn: &rusqlite::Connection) -> TestResult {
    for table in [
        "workflow_board_cards",
        "workflow_board_cli_imports",
        "workflow_board_approvals",
        "workflow_board_cli_mapping_receipts",
        "workflow_board_cli_mapping_heads",
        "workflow_board_cli_spec_mapping_confirmations",
        "workflow_board_cli_plan_mapping_confirmations",
        "workflow_board_decisions",
        "workflow_board_decision_graphs",
        "workflow_board_decision_graph_resolutions",
        "workflow_board_decision_graph_approvals",
        "workflow_board_cli_method_completions",
        "workflow_board_cli_method_completion_heads",
        "workflow_board_method_selection_receipts",
        "workflow_board_acceptance_observations",
        "workflow_board_delivery_receipts",
        "workflow_board_delivery_commit_proofs",
        "auth_sessions",
        "orchestration_v2_effect_outbox",
    ] {
        let count: u64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 0, "history cannot create live {table}");
    }
    Ok(())
}
