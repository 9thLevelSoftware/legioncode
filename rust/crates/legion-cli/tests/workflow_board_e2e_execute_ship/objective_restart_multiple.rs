use super::super::{
    support::{CrashableHarness, next_id},
    support_board::{create_project, get_card, setup_spec_approved_card_with_model},
    support_m3_mocks::{editor_model, install_editors, valid_plan_update_payload},
};
use super::{
    OBJECTIVE, PROJECT, await_blocker, provider_run_identity, subscribe_board, thread_projection,
};
use crate::workflow_board_e2e::{
    TestResult, git_fixtures::create_worktree, ws_rpc::OpaqueWsClient,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

const OUTPUT: &str = "src/required-output.txt";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "One continuous restart and repair scenario"
)]
async fn saved_objective_restart_repairs_missing_output_and_finishes_original_multiple_cards()
-> TestResult {
    let mut host = CrashableHarness::start(true)?;
    let token = host.pair_client("multi-objective-owner", None).await?;
    let mut ws = host.connect_ws(&token).await?;
    create_project(
        &mut ws,
        PROJECT,
        "Multi-card objective restart",
        host.workspace_dir(),
    )
    .await?;
    let first_root = host.temp_root().join("objective-first");
    let second_root = host.temp_root().join("objective-second");
    create_worktree(host.workspace_dir(), &first_root, "test/objective-first")?;
    create_worktree(host.workspace_dir(), &second_root, "test/objective-second")?;
    install_editors(
        &mut ws,
        &[
            (
                "edit-first",
                "if (fs.existsSync('src/required-output.txt')) fs.appendFileSync('src/required-output.txt', 'agent');",
            ),
            (
                "edit-second",
                "fs.mkdirSync('src', { recursive: true }); fs.writeFileSync('src/second.txt', 'agent');",
            ),
        ],
    )
    .await?;
    let first = approve_single_task(&mut ws, &first_root, "TSK-A", Some(OUTPUT)).await?;
    let second = approve_single_task(&mut ws, &second_root, "TSK-B", None).await?;
    let stream = subscribe_board(&mut ws).await?;
    let authorized = ws.call_ok(&next_id("multi-authorize"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"authorize","objectiveId":OBJECTIVE,"cardIds":[first,second],"maxDispatches":3}})).await?;
    assert_eq!(authorized["status"], "running");
    let blocked = await_blocker(&mut ws, &stream).await?;
    let card = get_card(&mut ws, &first).await?;
    assert_missing_output_blocker(&card)?;
    assert!(!first_root.join(OUTPUT).exists());
    let before = durable_identity(&host)?;
    assert_eq!(
        before["dispatches"].as_array().ok_or("dispatches")?.len(),
        1
    );
    let first_attempt = before["dispatches"][0].clone();
    assert_eq!(first_attempt["cardId"], first);
    let first_projection = thread_projection(&mut ws, &first_attempt["threadId"]).await?;
    assert_eq!(
        first_projection["runs"]
            .as_array()
            .ok_or("Replay run")?
            .len(),
        1
    );
    drop(ws);
    host.restart_server()?;
    let mut ws = host.connect_ws(&token).await?;
    let recovered = objective(&mut ws).await?;
    assert_eq!(
        recovered, blocked,
        "restart cannot silently repair or renew saved authority"
    );
    assert_eq!(durable_identity(&host)?, before);
    assert_resume_refused_until_native_retry(&mut ws).await?;
    pause_recovered_objective(&mut ws).await?;
    assert_eq!(
        provider_run_identity(&thread_projection(&mut ws, &first_attempt["threadId"]).await?)?,
        provider_run_identity(&first_projection)?
    );
    let stream = subscribe_board(&mut ws).await?;
    repair_and_resume(&mut ws, &first_root, &first).await?;
    let complete = await_complete(&mut ws, &stream).await?;
    assert_eq!(complete["objectiveId"], authorized["objectiveId"]);
    assert_eq!(complete["tasks"], authorized["tasks"]);
    assert_eq!(complete["actor"], authorized["actor"]);
    assert_eq!(
        complete["baselineId"],
        Value::Null,
        "this bounded fixture has no Product-linked scope"
    );
    let after = durable_identity(&host)?;
    assert_eq!(after["authority"], before["authority"]);
    let dispatches = after["dispatches"].as_array().ok_or("final dispatches")?;
    assert_eq!(
        dispatches.len(),
        3,
        "failed original, authorized retry, and second original card only"
    );
    let mut retired = first_attempt.clone();
    retired["reservationState"] = json!("failed");
    assert_eq!(
        dispatches[0], retired,
        "only the failed reservation disposition changes; original run identity remains"
    );
    assert_eq!(dispatches[1]["cardId"], first);
    assert_eq!(dispatches[1]["taskId"], "TSK-A");
    assert_eq!(dispatches[2]["cardId"], second);
    assert_eq!(dispatches[2]["taskId"], "TSK-B");
    assert_real_dispatches(&mut ws, dispatches).await?;
    assert_eq!(
        provider_run_identity(&thread_projection(&mut ws, &first_attempt["threadId"]).await?)?,
        provider_run_identity(&first_projection)?
    );
    assert_cards_complete_not_delivered(&mut ws, &[&first, &second]).await?;
    eprintln!(
        "MULTI_OBJECTIVE_RESTART_PROOF objective={} cards=[{},{}] intendedReservations=3 originalRun={} status=executionComplete; human-authored missing-output repair, scripted completion, no semantic model review/Product linkage",
        OBJECTIVE, first, second, first_attempt["stageRunId"]
    );
    ws.interrupt(&stream).await?;
    Ok(())
}

async fn assert_cards_complete_not_delivered(
    ws: &mut OpaqueWsClient,
    cards: &[&str],
) -> TestResult {
    for id in cards {
        let card = get_card(ws, id).await?;
        assert_eq!(card["taskExecutions"][0]["status"], "completed");
        assert!(
            card.get("deliveryReceipt").is_none_or(Value::is_null),
            "Execute completion must not accept or deliver a change"
        );
    }
    Ok(())
}

async fn pause_recovered_objective(ws: &mut OpaqueWsClient) -> TestResult {
    let current = objective(ws).await?;
    let paused = ws.call_ok(&next_id("recovered-pause"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":current["revision"],"status":"paused"}})).await?;
    assert_eq!(paused["status"], "paused");
    Ok(())
}

async fn repair_and_resume(ws: &mut OpaqueWsClient, root: &Path, card_id: &str) -> TestResult {
    let before = objective(ws).await?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join(OUTPUT),
        "Human fixture supplies the missing approved inert artifact\n",
    )?;
    assert_resume_refused_until_native_retry(ws).await?;
    let card = get_card(ws, card_id).await?;
    ws.call_ok(&next_id("multi-retry"),"workflowBoard.retryStep",json!({"cardId":card_id,"expectedRevision":card["revision"],"stepKind":"task","targetId":"TSK-A"})).await?;
    let current = objective(ws).await?;
    assert_eq!(
        current["status"], before["status"],
        "repair does not implicitly resume objective authority"
    );
    ws.call_ok(&next_id("multi-resume"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":current["revision"],"status":"running"}})).await?;
    Ok(())
}

async fn assert_resume_refused_until_native_retry(ws: &mut OpaqueWsClient) -> TestResult {
    let before = objective(ws).await?;
    let exit = ws.call_unary(&next_id("unrepaired-resume"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":before["revision"],"status":"running"}})).await?;
    assert!(
        matches!(exit, legion_protocol::rpc_codec::RpcExit::Failure { .. }),
        "unrepaired task must retain its exact blocker"
    );
    assert_eq!(
        objective(ws).await?,
        before,
        "failed resume cannot renew or alter saved authority"
    );
    Ok(())
}

async fn approve_single_task(
    ws: &mut OpaqueWsClient,
    root: &Path,
    task: &str,
    output: Option<&str>,
) -> TestResult<String> {
    let model = editor_model(if output.is_some() {
        "edit-first"
    } else {
        "edit-second"
    });
    let (card, revision) =
        setup_spec_approved_card_with_model(ws, PROJECT, root, task, vec![], vec![], model).await?;
    let mut definition = json!({"taskId":task,"title":"Bounded inert scripted task","filesAllowed":[output.unwrap_or("src/second.txt")],"testingMethod":"existing-checks"});
    if let Some(output) = output {
        definition["expectedArtifacts"] = json!([output]);
    }
    let payload = valid_plan_update_payload(
        &card,
        revision,
        json!([definition]),
        json!([]),
        json!([{"criterionId":"AC-1","method":"manual","procedure":"Inspect local fixture"},{"criterionId":"AC-2","method":"manual","procedure":"Inspect local fixture"}]),
    );
    let plan = ws
        .call_ok(&next_id("multi-plan"), "workflowBoard.updatePlan", payload)
        .await?;
    ws.call_ok(
        &next_id("multi-approve"),
        "workflowBoard.approvePlan",
        json!({"cardId":card,"expectedRevision":plan["revision"]}),
    )
    .await?;
    Ok(card)
}
fn assert_missing_output_blocker(card: &Value) -> TestResult {
    let tasks = card["taskExecutions"]
        .as_array()
        .ok_or("native task executions")?;
    assert!(
        tasks.iter().any(|task| task["taskId"] == "TSK-A"
            && task["status"] == "blocked"
            && task["lastError"].as_str().is_some_and(|message| message
                .contains("Required task output")
                && message.contains(OUTPUT))),
        "{card}"
    );
    Ok(())
}
async fn objective(ws: &mut OpaqueWsClient) -> TestResult<Value> {
    ws.call_ok(
        &next_id("multi-state"),
        "workflowBoard.getExecutionObjective",
        json!({"projectId":PROJECT}),
    )
    .await
}
async fn await_complete(ws: &mut OpaqueWsClient, stream: &str) -> TestResult<Value> {
    loop {
        let state = objective(ws).await?;
        if state["status"] == "executionComplete" {
            return Ok(state);
        }
        assert_eq!(
            state["status"], "running",
            "authorized repair must advance the original objective: {state}"
        );
        ws.next_chunk_for(stream).await?;
    }
}
async fn assert_real_dispatches(ws: &mut OpaqueWsClient, rows: &[Value]) -> TestResult {
    let mut keys = BTreeSet::new();
    let mut stages = BTreeSet::new();
    for row in rows {
        assert!(keys.insert(row["stableLaunchKey"].as_str().ok_or("launch key")?));
        assert!(stages.insert(row["stageRunId"].as_str().ok_or("stage")?));
        let projection = thread_projection(ws, &row["threadId"]).await?;
        let runs = projection["runs"].as_array().ok_or("real provider runs")?;
        assert_eq!(
            runs.len(),
            1,
            "each intended reservation has exactly one real scripted turn"
        );
        assert!(matches!(
            runs[0]["status"].as_str(),
            Some("completed" | "failed" | "interrupted")
        ));
        let workflow = ws
            .call_ok(
                &next_id("multi-workflow"),
                "workflows.get",
                json!({"runId":row["workflowRunId"]}),
            )
            .await?;
        assert_eq!(workflow["run"]["runId"], row["workflowRunId"]);
    }
    Ok(())
}
fn durable_identity(host: &CrashableHarness) -> TestResult<Value> {
    let conn = host.open_db_readonly()?;
    let mut query=conn.prepare("SELECT d.sequence,d.card_id,d.task_id,d.stable_launch_key,d.state,s.id,s.thread_id,s.workflow_run_id,s.status FROM workflow_objective_dispatches d JOIN workflow_board_stage_runs s ON s.stable_launch_key=d.stable_launch_key WHERE d.objective_id=?1 ORDER BY d.sequence")?;
    let rows=query.query_map([OBJECTIVE],|row|Ok(json!({"sequence":row.get::<_,u64>(0)?,"cardId":row.get::<_,String>(1)?,"taskId":row.get::<_,String>(2)?,"stableLaunchKey":row.get::<_,String>(3)?,"reservationState":row.get::<_,String>(4)?,"stageRunId":row.get::<_,String>(5)?,"threadId":row.get::<_,String>(6)?,"workflowRunId":row.get::<_,String>(7)?,"stageStatus":row.get::<_,String>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_objective_dispatches WHERE objective_id=?1",
            [OBJECTIVE],
            |row| row.get::<_, usize>(0)
        )?,
        rows.len(),
        "no unlinked reservation may be hidden"
    );
    let snapshot: String = conn.query_row(
        "SELECT snapshot_json FROM workflow_execution_objectives WHERE objective_id=?1",
        [OBJECTIVE],
        |row| row.get(0),
    )?;
    let snapshot: Value = serde_json::from_str(&snapshot)?;
    Ok(
        json!({"dispatches":rows,"authority":{"objectiveId":snapshot["objectiveId"],"maxDispatches":snapshot["maxDispatches"],"actor":snapshot["actor"],"sessionId":snapshot["sessionId"],"environmentId":snapshot["environmentId"],"baselineId":snapshot["baselineId"],"tasks":snapshot["tasks"],"checkoutBindings":snapshot["checkoutBindings"]}}),
    )
}
