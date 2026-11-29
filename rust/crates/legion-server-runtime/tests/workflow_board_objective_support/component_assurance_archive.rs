#[path = "verification_output_archive.rs"]
mod output;

pub(super) fn assert_generated_output(
    orchestrator: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::ids::WorkflowCardId,
    receipt: &legion_contracts::workflow_board::VerificationOutputReceipt,
) -> super::TestResult {
    output::assert_generated(orchestrator, card, receipt)
}

use legion_contracts::{ids::WorkflowCardId, workflow_board::product::ProductTargetAction};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    product_target_repo::{
        ProductTargetCommand, apply_product_command, export_product_intent, get_product,
        restore_product_intent,
    },
    sqlite::SqliteStore,
};
use serde_json::json;

pub(super) fn assert_generated(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
) -> super::TestResult {
    assert_generated_case(orchestrator, card, 2, false, false)
}
pub(super) fn assert_generated_set(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
) -> super::TestResult {
    assert_generated_case(orchestrator, card, 4, true, false)
}
pub(super) fn assert_generated_knowledge(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
) -> super::TestResult {
    assert_generated_case(orchestrator, card, 2, false, true)
}
fn assert_generated_case(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
    expected_receipts: usize,
    set: bool,
    knowledge: bool,
) -> super::TestResult {
    let bundle = export_fixture(orchestrator, card)?;
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(
        value["schemaVersion"],
        if knowledge {
            10
        } else if set {
            9
        } else {
            8
        }
    );
    let history = &value["intent"]["cliAdoptionHistory"];
    let rows = history["records"].as_array().ok_or("history rows")?;
    if knowledge {
        assert_eq!(
            history["schemaVersion"],
            "legioncode-cli-adoption-history/v5"
        );
        let output = rows
            .iter()
            .filter(|row| row["kind"] == "verificationOutputReceipt")
            .collect::<Vec<_>>();
        assert_eq!(output.len(), 1);
        assert_eq!(output[0]["recordId"], "output-receipt");
    }
    let receipts: Vec<_> = rows
        .iter()
        .filter(|r| r["kind"] == "componentAssuranceReceipt")
        .collect();
    assert_eq!(receipts.len(), expected_receipts);
    if set {
        let sets: Vec<_> = rows
            .iter()
            .filter(|row| row["kind"] == "componentAssuranceSet")
            .collect();
        assert_eq!(sets.len(), 1);
        let payload: serde_json::Value =
            serde_json::from_str(sets[0]["payloadJson"].as_str().ok_or("set history")?)?;
        assert_eq!(payload["members"][0]["criterionId"], "AC-01");
        assert_eq!(payload["members"][1]["criterionId"], "AC-02");
        assert_eq!(payload["members"][0]["validatorId"], "native-price");
        assert_eq!(payload["members"][1]["validatorId"], "native-currency");
        assert_eq!(payload["members"][0]["ordinal"], 0);
        assert_eq!(payload["members"][1]["ordinal"], 1);
        for member in payload["members"].as_array().ok_or("ordered members")? {
            assert!(
                rows.iter()
                    .any(|row| row["kind"] == "componentAssuranceBinding"
                        && row["recordId"] == member["bindingDigest"])
            );
        }
    }
    let results: std::collections::BTreeSet<String> = receipts
        .iter()
        .map(|row| {
            let payload: serde_json::Value =
                serde_json::from_str(row["payloadJson"].as_str().expect("safe receipt"))
                    .expect("receipt JSON");
            payload["result"].as_str().expect("typed result").into()
        })
        .collect();
    assert_eq!(
        results,
        if knowledge {
            std::collections::BTreeSet::from(["passed".into()])
        } else {
            std::collections::BTreeSet::from(["passed".into(), "failed".into()])
        }
    );
    for row in rows.iter().filter(|r| {
        r["kind"]
            .as_str()
            .is_some_and(|k| k.starts_with("componentAssurance"))
    }) {
        let payload = row["payloadJson"].as_str().ok_or("native safe history")?;
        assert!(
            !payload.contains("recordedBySession")
                && !payload.contains("owner_token")
                && !payload.contains("ownerToken")
        );
    }
    if knowledge {
        for row in &receipts {
            let payload: serde_json::Value =
                serde_json::from_str(row["payloadJson"].as_str().ok_or("knowledge payload")?)?;
            assert_eq!(payload["knowledgeInputs"][0]["unitId"], "price-bytes");
            assert_eq!(
                payload["knowledgeInputs"][0]["projectionFormat"],
                "legion-knowledge-bytes/v1"
            );
            assert!(payload["knowledgeInputs"][0]["parserVersion"].is_null());
            assert!(payload["knowledgeInputs"][0].get("content").is_none());
        }
    }
    assert_cold_component_history(&bundle, history)
}

fn assert_cold_component_history(
    bundle: &legion_persistence::product_target_repo::ProductIntentBundle,
    history: &serde_json::Value,
) -> super::TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("cold-component-history.sqlite");
    {
        let destination = SqliteStore::open(&path)?;
        restore_product_intent(destination.connection(), "destination", bundle)?;
        assert_passive(destination.connection())?;
    }
    let cold = SqliteStore::open(&path)?;
    assert_passive(cold.connection())?;
    let exported = export_product_intent(cold.connection(), "destination")?.ok_or("cold export")?;
    assert_eq!(
        serde_json::to_value(exported)?["intent"]["cliAdoptionHistory"],
        *history
    );
    Ok(())
}

fn assert_passive(conn: &rusqlite::Connection) -> super::TestResult {
    for table in [
        "workflow_board_cards",
        "workflow_board_component_assurance_bindings",
        "workflow_board_component_assurance_heads",
        "workflow_board_component_assurance_claims",
        "workflow_board_planned_check_claims",
        "workflow_board_verification_output_receipts",
        "workflow_board_component_assurance_sets",
        "workflow_board_component_assurance_set_heads",
        "workflow_board_component_assurance_set_members",
        "workflow_board_method_selections",
        "auth_sessions",
    ] {
        assert_eq!(
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, u64>(0))?,
            0,
            "{table}"
        );
    }
    Ok(())
}

pub(super) fn export_fixture(
    orchestrator: &Orchestrator,
    card: &WorkflowCardId,
) -> Result<legion_persistence::product_target_repo::ProductIntentBundle, Box<dyn std::error::Error>>
{
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    let project = legion_persistence::workflow_board_repo::get_card_detail(&conn, card.as_str())?
        .card
        .project_id;
    let product = get_product(&conn, &project)?;
    if product.accepted.is_none() && product.draft.is_none() {
        apply_product_command(
            &conn,
            &ProductTargetCommand {
                project_id: project.clone(),
                command_id: "assurance-archive-product".into(),
                actor_id: "archive-fixture".into(),
                session_id: "archive-attribution".into(),
                expected_revision: product.revision,
                expected_baseline_id: None,
                action: ProductTargetAction::SaveDraft {
                    target: serde_json::from_value(
                        json!({"title":"Assurance history","purpose":"Retain bounded source","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"json","title":"JSON","outcome":"Validate declared input"}],"journeys":[],"requirements":[]}),
                    )?,
                },
            },
            "2026-11-29T00:00:00Z",
        )?;
    }
    Ok(export_product_intent(&conn, &project)?.ok_or("native portable intent")?)
}
