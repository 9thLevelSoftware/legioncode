use super::{TestResult, plan_mapping, preview_input, setup_m2_board};
use legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput;
use legion_persistence::workflow_board_repo::{
    cli_adoption_spec_mapping as mapping, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};
fn assurance(spec: &str) -> serde_json::Value {
    json!({"schemaVersion":"legion-cli-assurance-plan/v1","specId":spec,"acceptanceIds":["AC-01"],"taskIds":["task"],"security":{"mode":"adapter-default","sources":[],"sinks":[],"transformations":[],"tasks":[],"externalCalls":[]},"knowledge":[],"validators":[{"id":"coverage-validator","extensionRef":"extension:json-contract","extensionCheckId":"json-contract","componentSha256":"a".repeat(64),"inputUnitIds":[],"inputFiles":["src/input.rs"],"acceptanceIds":["AC-01"],"configuration":{"assertions":[{"id":"expected-output","predicate":{"file":"src/input.rs","pointer":"","op":"eq","expected":"preserved"}}]}}],"delivery":{"artifacts":[]}})
}
#[tokio::test]
async fn assurance_source_is_exact_bounded_unprivileged_and_requires_real_native_validator()
-> TestResult {
    for selected in [true, false] {
        Box::pin(prove_assurance_scope(selected)).await?;
    }
    Ok(())
}
async fn prove_assurance_scope(selected: bool) -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let spec = if selected { "spec-integrity" } else { "other" };
    if !selected {
        let dir = root.join(".legion-cli/specs/other");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("SPEC.md"),
            "---\nschemaVersion: legion-cli-spec/v1\nid: other\ntitle: Other source\nproblem: Other scope\nacceptance: []\n---\n",
        )?;
    }
    let raw = assurance(spec);
    let path = root.join(".legion-cli/workflow/assurance-plan.yaml");
    fs::write(&path, serde_json::to_vec(&raw)?)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("assurance-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model(),"acknowledgeUnsupportedPolicies":true}))?,preparation_proposal:preview.spec_manifest.iter().find(|entry|entry.spec_id=="spec-integrity").ok_or("selected source")?.preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|source| source.adoption.as_ref())
        .ok_or("draft")?;
    let capture = draft.assurance_source.as_ref().ok_or("assurance capture")?;
    let record = &capture.records[0];
    assert_eq!(record.payload, Some(raw));
    assert_eq!(record.source_spec_id.as_deref(), Some(spec));
    assert!(record.source_spec.is_some());
    assert_eq!(
        record.validators[0].id.as_deref(),
        Some("coverage-validator")
    );
    assert_eq!(
        record.validators[0].component_digest.as_deref(),
        Some("a".repeat(64).as_str())
    );
    assert_eq!(
        record.validators[0].input_files,
        Some(vec!["src/input.rs".into()])
    );
    assert_eq!(
        record.blockers[0].code,
        "native_assurance_execution_unavailable"
    );
    assert_cold_capture(&orch, adopted.card_id.as_str(), capture)?;
    assert_missing_assurance_proof(&orch, adopted.card_id.as_str(), selected)?;
    let input = mapping::ConfirmSpecMappingInput {
        receipt_id: "assurance-spec-confirm".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    let result = board
        .confirm_cli_spec_mapping(
            &input,
            DecisionPrincipal {
                subject: &human.subject,
                session: &human.session_id,
            },
        )
        .await;
    if selected {
        let refusal = result.expect_err(
            "Acknowledged source validator cannot replace native independently attested evidence",
        );
        assert!(refusal.message.contains("assurance"), "{refusal:?}");
    } else {
        result?;
    }
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let confirmed:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_cli_spec_mapping_confirmations WHERE receipt_id='assurance-spec-confirm'",[],|row|row.get(0))?;
    assert_eq!(confirmed, i64::from(!selected));
    Ok(())
}
fn assert_cold_capture(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    expected: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSource,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let path = conn.path().ok_or("database")?;
    let reopened = legion_persistence::sqlite::SqliteStore::open(path)?;
    let row = legion_persistence::workflow_board_repo::get_cli_import_by_card(
        reopened.connection(),
        card,
    )?
    .ok_or("import")?;
    let source: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
        serde_json::from_str(&row.import_provenance_json)?;
    assert_eq!(
        source
            .adoption
            .as_ref()
            .and_then(|draft| draft.assurance_source.as_ref()),
        Some(expected)
    );
    Ok(())
}

fn assert_missing_assurance_proof(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    selected: bool,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    conn.execute_batch("SAVEPOINT assurance_missing_metadata")?;
    if selected {
        conn.execute("UPDATE workflow_board_cli_imports SET import_provenance_json=json_remove(import_provenance_json,'$.adoption.assuranceSource') WHERE card_id=?1",[card])?;
    } else {
        conn.execute("UPDATE workflow_board_cli_imports SET import_provenance_json=json_set(import_provenance_json,'$.adoption.assuranceSource.digest','sha256:stale') WHERE card_id=?1",[card])?;
    }
    assert!(mapping::validate_current_subject(&conn, card).is_err());
    conn.execute_batch(
        "ROLLBACK TO assurance_missing_metadata; RELEASE assurance_missing_metadata",
    )?;
    Ok(())
}
