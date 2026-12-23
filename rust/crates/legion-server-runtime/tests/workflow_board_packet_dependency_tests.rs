#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use legion_contracts::workflow_board::WorkflowBoardTaskTestingMethod;
use serde_json::{Value, json};
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[tokio::test]
async fn dependency_handoff_freezes_exact_native_completion_and_reuses_historical_bytes()
-> TestResult {
    for scenario in [
        "native",
        "missing",
        "foreign",
        "stale",
        "ambiguous",
        "skipped",
        "missingPlan",
        "contractDrift",
        "digestDrift",
    ] {
        Box::pin(prove(scenario)).await?;
    }
    Ok(())
}

async fn prove(scenario: &str) -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let mut dependency = m3_support::m3_task("prior", vec!["README.md"], vec![], &[]);
    dependency.expected_artifacts = Some(vec!["README.md".into()]);
    dependency.testing_method = WorkflowBoardTaskTestingMethod::ExistingChecks;
    dependency.verification_commands = None;
    let mut downstream = m3_support::m3_task("next", vec!["next.txt"], vec![], &["prior"]);
    downstream.testing_method = WorkflowBoardTaskTestingMethod::ExistingChecks;
    downstream.verification_commands = None;
    let mapping = serde_json::from_value(
        json!({"criterionId":"AC-1","method":"manual","procedure":"Inspect the bounded fixture output."}),
    )?;
    let (card, revision) = Box::pin(m3_support::setup_approved_m3_card(
        &board,
        None,
        vec![dependency, downstream],
        vec![],
        vec![mapping],
    ))
    .await?;
    let first = board
        .start_stage(&serde_json::from_value(
            json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"prior"}),
        )?)
        .await?;
    std::fs::write(std::path::Path::new(&root).join("README.md"), "agent edit")?;
    let completed = board
        .complete_task_from_stage(
            card.as_str(),
            first.stage_run_id.as_str(),
            "prior",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        completed.task_executions[0].status,
        legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        perturb(&conn, card.as_str(), first.stage_run_id.as_str(), scenario)?;
    }
    if scenario == "missingPlan" {
        let before = launch_counts(&orch, card.as_str())?;
        let error=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":completed.summary.revision,"stage":"execute","taskId":"next"}))?).await.expect_err("Missing Plan retains its existing native admission refusal");
        assert_eq!(
            error.code,
            legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::PlanNotApproved
        );
        assert_eq!(launch_counts(&orch, card.as_str())?, before);
        return Ok(());
    }
    let next = board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":completed.summary.revision,"stage":"execute","taskId":"next"}))?).await?;
    let directory = std::path::Path::new(&root)
        .join(".legion/workflows")
        .join(card.as_str())
        .join("packets")
        .join(next.stage_run_id.as_str());
    let packet_bytes = std::fs::read(directory.join("packet.json"))?;
    let packet: Value = serde_json::from_slice(&packet_bytes)?;
    let handoff = &packet["dependencyHandoffs"];
    assert_eq!(handoff["schemaVersion"], 1);
    let row = expected_dependency(handoff, matches!(scenario, "contractDrift" | "digestDrift"))?;
    if scenario == "native" {
        assert_eq!(row["completion"]["status"], "nativeCompleted");
        assert_eq!(
            row["completion"]["witness"]["stageRunId"],
            first.stage_run_id.as_str()
        );
        assert_eq!(
            row["completion"]["witness"]["completionRevision"],
            completed.summary.revision
        );
        assert!(
            row["completion"]["witness"]["completionPayloadDigest"]
                .as_str()
                .is_some_and(|value| value.starts_with("sha256:"))
        );
        let brief = std::fs::read(directory.join("execute-brief.md"))?;
        {
            let conn = orch.sink().db().lock().map_err(|_| "db")?;
            conn.execute("UPDATE workflow_board_tasks SET active_stage_run_id=NULL WHERE card_id=?1 AND task_id='prior'",[card.as_str()])?;
        }
        let resumed=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":next.revision,"stage":"execute","taskId":"next"}))?).await?;
        assert_eq!(resumed.stage_run_id, next.stage_run_id);
        assert_eq!(std::fs::read(directory.join("packet.json"))?, packet_bytes);
        assert_eq!(std::fs::read(directory.join("execute-brief.md"))?, brief);
    } else {
        assert_ne!(row["completion"]["status"], "nativeCompleted");
        if matches!(scenario, "contractDrift" | "digestDrift") {
            assert_eq!(row["completion"]["reason"], "approvedTaskDigestMismatch");
        }
        assert!(row["completion"]["witness"].is_null());
    }
    Ok(())
}

fn expected_dependency(
    handoff: &Value,
    unapproved: bool,
) -> Result<&Value, Box<dyn std::error::Error>> {
    assert_eq!(handoff["items"].as_array().ok_or("handoff items")?.len(), 1);
    let row = &handoff["items"][0];
    assert_eq!(row["taskId"], "prior");
    assert_eq!(handoff["scope"], "directApprovedTaskDependencies");
    assert_eq!(
        row["approvedContract"]["expectedArtifacts"],
        json!(["README.md"])
    );
    if unapproved {
        assert!(row["contractDigest"].is_null());
    } else {
        assert!(
            row["contractDigest"]
                .as_str()
                .is_some_and(|value| value.starts_with("sha256:"))
        );
    }

    Ok(row)
}

fn perturb(conn: &rusqlite::Connection, card: &str, stage: &str, scenario: &str) -> TestResult {
    match scenario {
        "missing" => {
            conn.execute("UPDATE workflow_board_tasks SET active_stage_run_id=NULL WHERE card_id=?1 AND task_id='prior'",[card])?;
        }
        "foreign" => {
            conn.execute(
                "UPDATE workflow_board_stage_runs SET task_id='other' WHERE id=?1",
                [stage],
            )?;
        }
        "stale" => {
            conn.execute(
                "UPDATE workflow_board_stage_runs SET card_revision=0 WHERE id=?1",
                [stage],
            )?;
        }
        "ambiguous" => {
            conn.execute("UPDATE workflow_board_revisions SET kind='task_completed',created_at=(SELECT completed_at FROM workflow_board_tasks WHERE card_id=?1 AND task_id='prior'),payload_json=(SELECT payload_json FROM workflow_board_revisions WHERE card_id=?1 AND kind='task_completed' ORDER BY revision DESC LIMIT 1) WHERE card_id=?1 AND revision=(SELECT max(revision)-1 FROM workflow_board_revisions WHERE card_id=?1)",[card])?;
        }
        "contractDrift" => {
            conn.execute("UPDATE workflow_board_tasks SET title='Unapproved dependency contract' WHERE card_id=?1 AND task_id='prior'",[card])?;
        }
        "digestDrift" => {
            conn.execute("UPDATE workflow_board_tasks SET contract_digest=?2 WHERE card_id=?1 AND task_id='prior'",rusqlite::params![card,format!("sha256:{}","d".repeat(64))])?;
        }
        "missingPlan" => {
            conn.execute(
                "UPDATE workflow_board_cards SET plan_json=NULL WHERE card_id=?1",
                [card],
            )?;
        }
        "skipped" => {
            conn.execute("UPDATE workflow_board_tasks SET status='skipped' WHERE card_id=?1 AND task_id='prior'",[card])?;
        }
        _ => {}
    }
    Ok(())
}

fn launch_counts(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> Result<(i64, i64), Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    Ok((conn.query_row("SELECT count(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id='next'",[card],|row|row.get(0))?,conn.query_row("SELECT count(*) FROM orchestration_v2_effect_outbox WHERE effect_type IN ('provider-turn.start','provider-turn.restart')",[],|row|row.get(0))?))
}
