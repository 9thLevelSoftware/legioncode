use super::super::*;
use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDraftInput, WorkflowBoardPreviewCliImportResult,
};
use legion_persistence::{
    SqliteStore,
    product_target_repo::{
        ProductTargetCommand, apply_product_command, export_product_intent, restore_product_intent,
    },
};

pub(super) fn prove(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    preview: &WorkflowBoardPreviewCliImportResult,
) -> Result<String, Box<dyn std::error::Error>> {
    let proposal = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.native_preparation_proposal.clone())
        .ok_or("proposal")?;
    let input = WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?,
        preparation_proposal: proposal,
    };
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("historical-owner"),
        )?
    };
    let adopted = board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    let bundle = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        apply_product_command(
            &conn,
            &ProductTargetCommand {
                command_id: "historical-integration-product".into(),
                project_id: "proj-board-1".into(),
                actor_id: human.subject,
                session_id: human.session_id,
                expected_revision: 0,
                expected_baseline_id: None,
                action: ProductTargetAction::SaveDraft {
                    target: serde_json::from_value(
                        json!({"title":"Historical execution","purpose":"Preserve prior integration claims","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[],"journeys":[],"requirements":[]}),
                    )?,
                },
            },
            "2026-11-29T00:00:00Z",
        )?;
        export_product_intent(&conn, "proj-board-1")?.ok_or("bundle")?
    };
    let value = serde_json::to_value(&bundle)?;
    let history = &value["intent"]["cliAdoptionHistory"];
    let provenance = history["records"]
        .as_array()
        .ok_or("rows")?
        .iter()
        .find(|row| row["kind"] == "sourceProvenance")
        .ok_or("source provenance")?;
    let payload: serde_json::Value =
        serde_json::from_str(provenance["payloadJson"].as_str().ok_or("payload")?)?;
    assert_eq!(
        payload["historicalReceipts"],
        serde_json::to_value(&preview.historical_receipts)?
    );
    assert!(!serde_json::to_string(&bundle)?.contains("PRIVATE RAW LOG"));
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("cold-history.sqlite");
    {
        let cold = SqliteStore::open(&path)?;
        restore_product_intent(cold.connection(), "cold-project", &bundle)?;
        cold.close()?;
    }
    let cold = SqliteStore::open(&path)?;
    let reexport = serde_json::to_value(
        export_product_intent(cold.connection(), "cold-project")?.ok_or("reexport")?,
    )?;
    assert_eq!(reexport["intent"]["cliAdoptionHistory"], *history);
    let cards: u64 = cold.connection().query_row(
        "SELECT count(*) FROM workflow_board_cards WHERE card_id=?1",
        [adopted.card.summary.card_id.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(cards, 0);
    cold.close()?;
    eprintln!(
        "CLI_HISTORICAL_INTEGRATION commands=3 logs=present,missing,unavailable rawLogsCaptured=false currentAuthority=none coldHistoryExact=true"
    );
    Ok(adopted.card.summary.card_id.to_string())
}
