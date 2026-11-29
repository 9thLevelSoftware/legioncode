use super::{TestResult, WsTestClient, call_unary};
use legion_persistence::{
    product_target_repo::{ProductIntentBundle, export_product_intent, restore_product_intent},
    sqlite::SqliteStore,
};
use serde_json::{Value, json};

pub(super) async fn prove(
    human: &mut WsTestClient,
    server: &legion_cli::serve::RunningServer,
) -> TestResult {
    call_unary(human,"comparison-product-draft","workflowBoard.applyProductCommand",json!({"projectId":"proj-product","commandId":"comparison-export-product","expectedRevision":0,"expectedBaselineId":null,"action":{"type":"saveDraft","target":{"title":"Product","purpose":"Preserve historical design choices","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[],"journeys":[],"requirements":[]}}})).await?;
    let bundle = call_unary(
        human,
        "comparison-portable-export",
        "workflowBoard.exportProductIntent",
        json!({"projectId":"proj-product"}),
    )
    .await?;
    assert_eq!(bundle["schemaVersion"], 7);
    let history = &bundle["intent"]["cliAdoptionHistory"];
    assert_eq!(
        history["schemaVersion"],
        "legioncode-cli-adoption-history/v2"
    );
    assert_eq!(history["historicalOnly"], true);
    assert_eq!(history["restoredAuthority"], "none");
    let source = SqliteStore::open(&server.paths().db_path)?;
    assert_frozen_comparisons(source.connection(), history)?;
    let portable: ProductIntentBundle = serde_json::from_value(bundle)?;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("cold.sqlite");
    {
        let destination = SqliteStore::open(&path)?;
        restore_product_intent(destination.connection(), "restored-comparisons", &portable)?;
        assert_passive(destination.connection())?;
    }
    let cold = SqliteStore::open(&path)?;
    let exported = serde_json::to_value(
        export_product_intent(cold.connection(), "restored-comparisons")?
            .ok_or("restored bundle")?,
    )?;
    assert_eq!(exported["schemaVersion"], 7);
    assert_eq!(
        exported["intent"]["cliAdoptionHistory"],
        serde_json::to_value(&portable)?["intent"]["cliAdoptionHistory"]
    );
    assert_passive(cold.connection())?;
    Ok(())
}

fn assert_frozen_comparisons(conn: &rusqlite::Connection, history: &Value) -> TestResult {
    let rows = history["records"].as_array().ok_or("history rows")?;
    let subjects: Vec<_> = rows
        .iter()
        .filter(|r| r["kind"] == "comparisonSubject")
        .collect();
    assert_eq!(subjects.len(), 1);
    let payload: Value =
        serde_json::from_str(subjects[0]["payloadJson"].as_str().ok_or("subject bytes")?)?;
    let expected=conn.query_row("SELECT manifest_digest,graph_subject_json,comparisons_json,mapping_digest,mapping_revision,recorded_by,recorded_by_session,recorded_at FROM workflow_board_cli_comparison_mappings",[],|r|Ok(json!({"manifestDigest":r.get::<_,String>(0)?,"graphSubjectJson":r.get::<_,String>(1)?,"comparisonsJson":r.get::<_,String>(2)?,"mappingDigest":r.get::<_,String>(3)?,"mappingRevision":r.get::<_,u64>(4)?,"recordedBy":r.get::<_,String>(5)?,"recordedBySession":r.get::<_,String>(6)?,"recordedAt":r.get::<_,String>(7)?})))?;
    assert_eq!(payload, expected);
    let choices: Vec<_> = rows
        .iter()
        .filter(|r| r["kind"] == "comparisonSelection")
        .collect();
    assert_eq!(choices.len(), 2);
    for row in choices {
        let payload: Value =
            serde_json::from_str(row["payloadJson"].as_str().ok_or("choice bytes")?)?;
        let expected=conn.query_row("SELECT comparison_id,mapping_digest,option_id,rationale,answer,resolution_revision,recorded_by,recorded_by_session,recorded_at FROM workflow_board_cli_comparison_selections WHERE comparison_id=?1",[payload["comparisonId"].as_str().ok_or("comparison ID")?],|r|Ok(json!({"comparisonId":r.get::<_,String>(0)?,"mappingDigest":r.get::<_,String>(1)?,"optionId":r.get::<_,String>(2)?,"rationale":r.get::<_,String>(3)?,"answer":r.get::<_,String>(4)?,"resolutionRevision":r.get::<_,u64>(5)?,"recordedBy":r.get::<_,String>(6)?,"recordedBySession":r.get::<_,String>(7)?,"recordedAt":r.get::<_,String>(8)?})))?;
        assert_eq!(payload, expected);
        assert_eq!(payload["recordedBy"], "product-reviewer");
        assert_eq!(payload["optionId"], "A");
    }
    Ok(())
}

fn assert_passive(conn: &rusqlite::Connection) -> TestResult {
    for table in [
        "workflow_board_cli_comparison_mappings",
        "workflow_board_cli_comparison_selections",
        "workflow_board_cards",
        "workflow_board_cli_decision_mappings",
        "workflow_board_decisions",
        "workflow_board_decision_graphs",
        "workflow_board_decision_graph_resolutions",
        "workflow_board_cli_mapping_receipts",
        "workflow_board_approvals",
        "auth_sessions",
        "orchestration_v2_effect_outbox",
    ] {
        let count: i64 =
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(count, 0, "restore no active {table}");
    }
    Ok(())
}
