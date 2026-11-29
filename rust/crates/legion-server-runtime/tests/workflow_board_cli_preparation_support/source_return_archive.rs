use super::*;
use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_persistence::{
    SqliteStore,
    product_target_repo::{
        ProductTargetCommand, apply_product_command, export_product_intent, restore_product_intent,
    },
};
pub(super) fn prove(context: &Context, actor: DecisionPrincipal<'_>) -> TestResult {
    let bundle = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        apply_product_command(
            &conn,
            &ProductTargetCommand {
                command_id: "source-return-archive-product".into(),
                project_id: context.receipt.subject.project_id.to_string(),
                actor_id: actor.subject.into(),
                session_id: actor.session.into(),
                expected_revision: 0,
                expected_baseline_id: None,
                action: ProductTargetAction::SaveDraft {
                    target: serde_json::from_value(
                        json!({"title":"Source return custody","purpose":"Retain explicit reopening history","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"source","title":"Source","outcome":"Keep exact return custody"}],"journeys":[],"requirements":[]}),
                    )?,
                },
            },
            "2026-11-29T00:00:00Z",
        )?;
        export_product_intent(&conn, context.receipt.subject.project_id.as_str())?
            .ok_or("bundle")?
    };
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 13);
    let history = &value["intent"]["cliAdoptionHistory"];
    assert_eq!(
        history["schemaVersion"],
        "legioncode-cli-adoption-history/v8"
    );
    let native = context.board.cli_source_return_history(&TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    })?;
    let genesis = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        repo::cli_source_revision::genesis_review(&conn, context.receipt.subject.card_id.as_str())?
    };
    let rows = history["records"]
        .as_array()
        .ok_or("records")?
        .iter()
        .filter(|row| row["kind"] == "sourceRevisionReturn")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    for row in rows {
        let payload: serde_json::Value =
            serde_json::from_str(row["payloadJson"].as_str().ok_or("payload")?)?;
        let receipt: ReturnReceipt = serde_json::from_value(payload["receipt"].clone())?;
        assert!(native.receipts.contains(&receipt));
        assert_eq!(payload["sourceReview"], serde_json::to_value(&genesis)?);
        assert!(
            !row["payloadJson"]
                .as_str()
                .ok_or("payload")?
                .contains(&context.session)
        );
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("cold-source-return.sqlite");
    {
        let cold = SqliteStore::open(&path)?;
        restore_product_intent(cold.connection(), "cold-project", &bundle)?;
        cold.close()?;
    }
    let cold = SqliteStore::open(&path)?;
    let actual = serde_json::to_value(
        export_product_intent(cold.connection(), "cold-project")?.ok_or("reexport")?,
    )?;
    assert_eq!(actual["schemaVersion"], 13);
    assert_eq!(actual["intent"]["cliAdoptionHistory"], *history);
    assert_no_authority(&cold, context.receipt.subject.card_id.as_str())?;
    eprintln!(
        "CLI_SOURCE_RETURN_ARCHIVE authenticReturns=2 originalReviewExact=true bundle=13 history=v8 coldReexportExact=true restoredEpochAbsent=true authority=none"
    );
    cold.close()?;
    Ok(())
}

fn assert_no_authority(cold: &SqliteStore, card: &str) -> TestResult {
    for table in [
        "workflow_board_cli_source_returns",
        "workflow_board_cli_source_epochs",
        "workflow_board_cli_source_reviews",
        "workflow_board_cli_source_revision_proposals",
        "workflow_board_cli_mapping_receipts",
        "workflow_board_cli_mapping_heads",
        "workflow_board_cli_spec_mapping_confirmations",
        "workflow_board_cli_plan_mapping_confirmations",
        "workflow_board_cards",
        "workflow_board_cli_imports",
        "workflow_board_approvals",
        "auth_sessions",
        "orchestration_v2_effect_outbox",
    ] {
        let count: u64 =
            cold.connection()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(count, 0, "passive archive activated {table}");
    }
    assert_eq!(
        repo::cli_source_revision::current_ref(cold.connection(), card)?,
        None
    );
    Ok(())
}
