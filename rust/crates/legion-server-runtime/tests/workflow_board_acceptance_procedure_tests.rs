#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;
use m3_support::{m3_task, setup_approved_m3_card};
use serde_json::json;
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[tokio::test]
async fn exact_procedure_is_approved_persisted_and_never_downgraded_by_old_payload() -> TestResult {
    let (_temp, _orch, board, _root) = setup_m2_board()?;
    let definition = json!({"id":"reload","procedure":"Open the test fixture, restart, and reopen the saved session.","expectedObservation":{"kind":"observation","text":"The signed-in user and saved session are restored."},"phase":"preDelivery","boundary":"real","fixtures":[]});
    let mapping = serde_json::from_value(
        json!({"criterionId":"AC-01","method":"manual","acceptanceProcedure":definition}),
    )?;
    let (id, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-1", vec!["src/session.rs"], vec![], &[])],
        vec![],
        vec![mapping],
    ))
    .await?;
    let detail = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":"proj-board-1"}),
    )?)?;
    let initial = serde_json::to_value(&detail)?;
    assert_eq!(
        initial["plan"]["acMappings"][0]["acceptanceProcedure"],
        definition
    );
    let digest = initial["acObservations"][0]["procedureDigest"].clone();
    assert!(digest.as_str().is_some_and(|s| s.starts_with("sha256:")));
    let mut updated_mapping = initial["plan"]["acMappings"][0].clone();
    updated_mapping["acceptanceProcedure"]["expectedObservation"]["text"] =
        json!("The same session and last saved view are restored.");
    let updated = board
        .update_plan(&serde_json::from_value(
            json!({"cardId":id,"expectedRevision":revision,"acMappings":[updated_mapping]}),
        )?)
        .await?;
    let refreshed = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":"proj-board-1"}),
    )?)?;
    let view = serde_json::to_value(&refreshed)?;
    assert_ne!(view["acObservations"][0]["procedureDigest"], digest);
    assert_ne!(
        updated.plan_digest,
        detail
            .plan
            .as_ref()
            .and_then(|plan| plan.plan_digest.clone())
    );
    assert_eq!(view["planApproval"]["status"], "stale");
    let mut legacy = view["plan"]["acMappings"][0].clone();
    legacy
        .as_object_mut()
        .ok_or("mapping")?
        .remove("acceptanceProcedure");
    assert!(
        board
            .update_plan(&serde_json::from_value(
                json!({"cardId":id,"expectedRevision":updated.revision,"acMappings":[legacy]})
            )?)
            .await
            .is_err()
    );
    let persisted = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":"proj-board-1"}),
    )?)?;
    assert_eq!(persisted.summary.revision, updated.revision);
    assert_eq!(
        serde_json::to_value(persisted)?["acObservations"][0]["procedureDigest"],
        view["acObservations"][0]["procedureDigest"]
    );
    Ok(())
}

#[tokio::test]
async fn exact_stdout_predicate_distinguishes_check_success_from_the_expected_observation()
-> TestResult {
    let (_temp, _orch, board, root) = setup_m2_board()?;
    let script = std::path::Path::new(&root).join("observe.cjs");
    let product = std::path::Path::new(&root).join("observation.txt");
    std::fs::write(&product, "ready\n")?;
    std::fs::write(
        &script,
        r#"process.stdout.write(require('node:fs').readFileSync('observation.txt'))"#,
    )?;
    let definition = json!({
        "id":"actual-output",
        "procedure":"Run the status interface and observe its complete output.",
        "expectedObservation":{"kind":"stdoutEquals","text":"ready"},
        "phase":"preDelivery",
        "boundary":"real",
        "fixtures":[]
    });
    let mapping = serde_json::from_value(json!({
        "criterionId":"AC-01","method":"automated","checkIds":["observe"],"acceptanceProcedure":definition
    }))?;
    let check = serde_json::from_value(json!({
        "id":"observe","criterionId":"AC-01","argv":["node","observe.cjs"]
    }))?;
    let (id, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-1", vec!["observation.txt"], vec![], &[])],
        vec![check],
        vec![mapping],
    ))
    .await?;

    let first = serde_json::to_value(
        board
            .run_planned_check(id.as_str(), "observe", None)
            .await?,
    )?;
    assert_eq!(first["checkReceipts"][0]["status"], "passed");
    assert_eq!(first["acObservations"][0]["status"], "fail");

    std::fs::write(&product, "ready")?;
    let second = serde_json::to_value(
        board
            .run_planned_check(id.as_str(), "observe", None)
            .await?,
    )?;
    assert_eq!(second["acObservations"][0]["status"], "pass");
    assert_eq!(
        second["acObservations"][0]["acceptanceProcedure"]["expectedObservation"],
        definition["expectedObservation"]
    );
    std::fs::write(&script, "process.stdout.write('tampered')")?;
    let tampered = board
        .run_planned_check(id.as_str(), "observe", None)
        .await
        .expect_err("verification input must remain protected");
    assert_eq!(
        tampered.code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::ContractConflict
    );
    Ok(())
}
