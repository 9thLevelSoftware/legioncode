use super::{TestResult, preview_input, setup_m2_board, support, write_equivalent_spec_source};
use legion_persistence::workflow_board_repo::{
    cli_adoption_decision_mapping as decisions, cli_adoption_spec_mapping as mapping,
    decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};

fn write_source(root: &Path) -> TestResult {
    write_equivalent_spec_source(root)?;
    let rows = json!([
        {"id":"D1","statement":"Historical fact","status":"accepted","planning":{"id":"D1","name":"Fact","question":"Is it local?","kind":"fact","blocking":true,"prerequisiteIds":[],"evidence":[{"kind":"user_report","statement":"Source report"}],"options":[],"resolution":{"disposition":"answered","response":"Source yes","resolvedAt":"2026-11-28T01:02:03Z"}}},
        {"id":"D2","statement":"Historical design","status":"accepted","planning":{"id":"D2","name":"Design","question":"Which boundary?","kind":"design","blocking":true,"prerequisiteIds":["D1"],"evidence":[],"options":[],"resolution":{"disposition":"answered","response":"Source design","resolvedAt":"2026-11-28T01:02:03Z"}}}
    ]);
    let spec = json!({"schemaVersion":"legion-cli-spec/v1","workflowPolicyVersion":2,"id":"spec-integrity","title":"Input integrity","problem":"Preserve exact preparation inputs","decisions":rows,"acceptance":[{"id":"AC-01","statement":"Preserve input identity"}]});
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        format!("---\n{spec}\n---\nContext.\n"),
    )?;
    let discuss = json!({"schemaVersion":"legion-cli-discuss/v1","decisions":rows});
    fs::write(
        root.join(".legion-cli/discuss/DISCUSS.md"),
        format!("---\n{discuss}\n---\n"),
    )?;
    Ok(())
}

pub(super) async fn prove_mapping() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    write_source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let input = legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?,
        preparation_proposal: preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|r| r.native_preparation_proposal.clone())
            .ok_or("proposal")?,
    };
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("decision-mapper"),
        )?
    };
    let adopted = board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|p| p.adoption.as_ref())
        .ok_or("draft")?;
    let manifest = draft.spec_obligations.as_ref().ok_or("manifest")?;
    let principal = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let seeded=board.explore_step(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"action":"step","continueRound":true,"answers":[{"decisionId":"D1","action":"edit","answer":"Old native yes"}]}))?).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute(
            "DELETE FROM workflow_board_decisions WHERE card_id=?1 AND decision_id='D2'",
            [adopted.card_id.as_str()],
        )?;
    }
    let map = decisions::MapCliDecisionsInput {
        graph: serde_json::from_value(
            json!({"cardId":adopted.card_id,"expectedRevision":seeded.revision,"graph":{"schemaVersion":"legioncode-decisions/v1","nodes":[{"decisionId":"D1","kind":"fact","blocking":true,"prerequisiteIds":[]},{"decisionId":"D2","kind":"design","blocking":true,"prerequisiteIds":["D1"]}]}}),
        )?,
        expected_manifest_digest: manifest.digest.clone(),
    };
    assert_invalid_mapping_is_refused(&board, &map, principal).await;
    assert_unseeded_source_decision(&orch, adopted.card_id.as_str())?;
    let mapped = board.map_cli_decisions(&map, principal).await?;
    assert_unresolved_source_decision(&orch, adopted.card_id.as_str())?;
    let mut confirm = mapping::ConfirmSpecMappingInput {
        receipt_id: "decision-equivalence".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(mapped.card_revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("digest")?,
        expected_manifest_digest: manifest.digest.clone(),
        predecessor_receipt_id: None,
    };
    assert!(
        board
            .confirm_cli_spec_mapping(&confirm, principal)
            .await
            .is_err()
    );
    let dependent = json!({"cardId":adopted.card_id,"expectedRevision":mapped.card_revision,"action":"step","continueRound":true,"answers":[{"decisionId":"D2","action":"edit","answer":"Native design"}]});
    assert!(
        board
            .explore_step(&serde_json::from_value(dependent)?)
            .await
            .is_err()
    );
    let first=board.explore_step(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":mapped.card_revision,"action":"step","continueRound":true,"answers":[{"decisionId":"D1","action":"edit","answer":"Native yes"}]}))?).await?;
    let second=board.explore_step(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":first.revision,"action":"step","continueRound":true,"answers":[{"decisionId":"D2","action":"edit","answer":"Native design"}]}))?).await?;
    confirm.expected_revision = i64::try_from(second.revision)?;
    board.confirm_cli_spec_mapping(&confirm, principal).await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":second.revision,"expectedDigest":confirm.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    assert_eq!(
        approved.card.summary.stage,
        legion_contracts::workflow_board::WorkflowBoardStage::Plan
    );
    let changed=board.explore_step(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":approved.card.summary.revision,"action":"step","continueRound":true,"answers":[{"decisionId":"D1","action":"edit","answer":"Changed prerequisite"}]}))?).await?;
    confirm.expected_revision = i64::try_from(changed.revision)?;
    confirm.receipt_id = "changed-decisions".into();
    confirm.predecessor_receipt_id = Some("decision-equivalence".into());
    assert!(
        board
            .confirm_cli_spec_mapping(&confirm, principal)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_invalid_mapping_is_refused(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    map: &decisions::MapCliDecisionsInput,
    principal: DecisionPrincipal<'_>,
) {
    let mut changed = map.clone();
    changed.graph.graph.nodes[0].blocking = false;
    assert!(board.map_cli_decisions(&changed, principal).await.is_err());
    assert!(
        board
            .map_cli_decisions(
                map,
                DecisionPrincipal {
                    subject: "forged",
                    session: "forged"
                }
            )
            .await
            .is_err()
    );
    assert!(
        board
            .set_decision_graph(&map.graph, principal)
            .await
            .is_err()
    );
}

fn assert_unseeded_source_decision(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let count: u64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_decisions WHERE card_id=?1 AND decision_id='D2'",
        [card],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}

fn assert_unresolved_source_decision(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let (prompt, status, answer, prerequisites): (String, String, Option<String>, String) = conn.query_row("SELECT prompt,status,answer,depends_on_json FROM workflow_board_decisions WHERE card_id=?1 AND decision_id='D2'",[card],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    assert_eq!(prompt, "Which boundary?");
    assert_eq!(status, "unresolved");
    assert_eq!(answer, None);
    assert_eq!(prerequisites, r#"["D1"]"#);
    Ok(())
}
