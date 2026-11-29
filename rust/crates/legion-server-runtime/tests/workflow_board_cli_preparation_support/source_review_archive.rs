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
                command_id: "source-review-archive-product".into(),
                project_id: context.receipt.subject.project_id.to_string(),
                actor_id: actor.subject.into(),
                session_id: actor.session.into(),
                expected_revision: 0,
                expected_baseline_id: None,
                action: ProductTargetAction::SaveDraft {
                    target: serde_json::from_value(
                        json!({"title":"Source review history","purpose":"Retain explicit review decisions","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"source","title":"Source","outcome":"Retain reviewed title"}],"journeys":[],"requirements":[]}),
                    )?,
                },
            },
            "2026-11-29T00:00:00Z",
        )?;
        export_product_intent(&conn, context.receipt.subject.project_id.as_str())?
            .ok_or("bundle")?
    };
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 12);
    let history = &value["intent"]["cliAdoptionHistory"];
    assert_eq!(
        history["schemaVersion"],
        "legioncode-cli-adoption-history/v7"
    );
    let rows = history["records"]
        .as_array()
        .ok_or("records")?
        .iter()
        .filter(|r| r["kind"] == "sourceRevisionReview")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3);
    let native = context.board.cli_title_source_review_history(&TitleQuery {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
    })?;
    for row in rows {
        let payload: serde_json::Value =
            serde_json::from_str(row["payloadJson"].as_str().ok_or("payload")?)?;
        let receipt: legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt =
            serde_json::from_value(payload)?;
        assert!(native.receipts.contains(&receipt));
        assert!(
            !row["payloadJson"]
                .as_str()
                .ok_or("payload")?
                .contains(&context.session)
        );
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("cold-source-review.sqlite");
    {
        let cold = SqliteStore::open(&path)?;
        restore_product_intent(cold.connection(), "cold-project", &bundle)?;
        cold.close()?;
    }
    let cold = SqliteStore::open(&path)?;
    let roundtrip = serde_json::to_value(
        export_product_intent(cold.connection(), "cold-project")?.ok_or("roundtrip")?,
    )?;
    assert_eq!(roundtrip["schemaVersion"], 12);
    assert_eq!(roundtrip["intent"]["cliAdoptionHistory"], *history);
    for table in [
        "workflow_board_cli_source_revision_proposals",
        "workflow_board_cli_source_reviews",
        "workflow_board_cli_source_epochs",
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
        assert_eq!(count, 0, "passive restore activated {table}");
    }
    assert_eq!(
        repo::cli_source_revision::current_ref(
            cold.connection(),
            context.receipt.subject.card_id.as_str()
        )?,
        None
    );
    eprintln!(
        "CLI_SOURCE_REVIEW_ARCHIVE realDecisions=3 bundle=12 history=v7 coldReexportExact=true liveSourceEpochAbsent=true authority=none"
    );
    cold.close()?;
    Ok(())
}
