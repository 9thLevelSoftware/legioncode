#[path = "verification_output_storage.rs"]
mod output_storage;
use super::{Context, TestResult};
use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceReceiptView as Receipt,
    WorkflowBoardComponentAssuranceSelection as Selection,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::fs;

pub(super) fn declare(plan: &mut Value) {
    plan["knowledge"] = json!([{"id":"price-bytes","statement":"The reviewed whole product JSON is the supplied knowledge source.",
        "source":{"path":"data/product.json"},"acceptanceIds":["AC-01"],"taskIds":["task"],"dependsOn":[],"checkIds":["native-price"]}]);
    plan["validators"][0]["inputUnitIds"] = json!(["price-bytes"]);
}
pub(super) async fn prove(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    selected: Selection,
    binding: String,
    context: Context<'_>,
    before: &Receipt,
) -> TestResult {
    assert_observation(
        before,
        "89653e39ea989d1d70dc904c11411ba28804d29c22ec98d92f8213b75e7167c8",
        "6e8704fa9237c9ec7f035582605a0dbac08d96134df7e68601a50e6934214631",
    )?;
    let candidate = candidate(context, card, &selected)?;
    let captured = candidate.capture()?;
    assert_eq!(
        captured.prepared.packet_sha256(),
        before.subject.packet_digest
    );
    let packet: Value = serde_json::from_slice(captured.prepared.packet())?;
    assert_eq!(packet["unitIds"], json!(["price-bytes"]));
    assert_eq!(
        packet["units"][0]["syntaxProjection"],
        json!({"format":"legion-knowledge-bytes/v1","encoding":"utf8","content":"{\"price\":10}"})
    );
    assert!(packet["units"][0].get("selector").is_none());
    let checkpoint = captured.checkpoint();
    let bytes = b"{ \"price\": 10 }\n";
    fs::write(context.root.join("data/product.json"), bytes)?;
    assert!(
        candidate.require_unchanged(&checkpoint).is_err(),
        "current source admission must refuse old whole-file bytes"
    );
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card}),
    )?)?;
    let previous = before.subject.packet_digest.clone();
    let input = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"source":selected,
        "commandId":"knowledge-whitespace","expectedRevision":current.summary.revision,"expectedBindingDigest":binding}),
    )?;
    let after = board.run_cli_component_assurance(&input, actor).await?;
    assert_ne!(
        after.subject.packet_digest, previous,
        "semantically equivalent bytes must stale knowledge packet"
    );
    assert_ne!(
        after.subject.source_snapshot_digest,
        before.subject.source_snapshot_digest
    );
    assert_eq!(
        after.outcome.as_ref().ok_or("outcome")?.result,
        legion_contracts::workflow_board::WorkflowBoardComponentAssuranceVerdict::Passed
    );
    assert_ne!(
        after
            .outcome
            .as_ref()
            .and_then(|v| v.evidence_digest.as_ref()),
        before
            .outcome
            .as_ref()
            .and_then(|v| v.evidence_digest.as_ref())
    );
    assert_eq!(
        board
            .run_cli_component_assurance(&input, actor)
            .await?
            .receipt_digest,
        after.receipt_digest
    );
    assert_observation(
        &after,
        "882e43c00e578e5d7c0ea2e6ab155a5e3e652dba9c5349641b8957084ea467db",
        "1551188d53f40de63e029d6cd68eb6525244845068244834931950e42cc5cd4f",
    )?;
    fs::remove_file(context.root.join("data/product.json"))?;
    let mut missing = input.clone();
    missing.command_id = "knowledge-missing".into();
    assert!(
        board
            .run_cli_component_assurance(&missing, actor)
            .await
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_component_assurance_claims WHERE command_id='knowledge-missing'", [], |row|row.get(0))?;
    assert_eq!(count, 0);
    drop(conn);
    fs::write(context.root.join("data/product.json"), bytes)?;
    output_storage::prove(context, card)?;
    super::archive::assert_generated_knowledge(context.orchestrator, card)?;
    eprintln!(
        "NATIVE_KNOWLEDGE_PROOF exact whole-file bytes, explicit fresh run, missing source refused before claim"
    );
    Ok(())
}

fn assert_observation(receipt: &Receipt, file_digest: &str, projection_digest: &str) -> TestResult {
    let observed = &receipt
        .outcome
        .as_ref()
        .ok_or("native outcome")?
        .knowledge_inputs;
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].unit_id, "price-bytes");
    assert_eq!(observed[0].path, "data/product.json");
    assert_eq!(observed[0].observed_file_digest, file_digest);
    assert_eq!(observed[0].syntax_digest, projection_digest);
    assert_eq!(observed[0].projection_format, "legion-knowledge-bytes/v1");
    assert!(observed[0].parser_version.is_none());
    Ok(())
}

fn candidate(
    context: Context<'_>,
    card: &legion_contracts::ids::WorkflowCardId,
    selected: &Selection,
) -> Result<
    legion_server_runtime::workflow_board_component_assurance::factory::SourceCandidate,
    Box<dyn std::error::Error>,
> {
    use legion_server_runtime::workflow_board_component_assurance::factory::{
        CandidateSelection, candidate,
    };
    let (draft, capture, _) = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::component_assurance_provenance(&conn,card.as_str())?
    };
    let manifest = draft.assurance_source.as_ref().ok_or("source manifest")?;
    let catalog =
        legion_server_runtime::workflow_board_component_catalog::load(Some(context.catalog))?
            .ok_or("catalog")?;
    Ok(candidate(
        context.root,
        &draft,
        manifest,
        &capture,
        CandidateSelection {
            plan_key: selected.plan_key.clone(),
            method_key: selected.method_key.clone(),
            criterion_id: selected.criterion_id.clone(),
            method_id: selected.method_id.clone(),
            validator_id: selected.validator_id.clone(),
            asset_entry_id: selected.asset_entry_id.clone(),
        },
        catalog.get(&selected.asset_entry_id).ok_or("entry")?,
    )?)
}
