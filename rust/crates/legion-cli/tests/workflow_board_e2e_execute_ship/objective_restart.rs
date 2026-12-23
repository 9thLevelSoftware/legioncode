#[path = "objective_restart_check.rs"]
mod check;
#[cfg(unix)]
#[path = "manual_check_restart.rs"]
mod manual;
#[path = "objective_restart_multiple.rs"]
mod multiple;
#[path = "objective_restart_provider.rs"]
mod provider;

use serde_json::{Value, json};

use super::support::{CrashableHarness, next_id};
use super::support_board::{create_project, setup_spec_approved_card_with_model};
use super::support_m3_mocks::{
    editor_model, install_editors, valid_plan_tasks, valid_plan_update_payload,
};
use crate::workflow_board_e2e::TestResult;
use crate::workflow_board_e2e::git_fixtures::create_worktree;
use crate::workflow_board_e2e::ws_rpc::OpaqueWsClient;

const PROJECT: &str = "objective-restart";
const OBJECTIVE: &str = "restart-bounded-objective";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::too_many_lines, reason = "One continuous restart scenario")]
async fn saved_objective_restart_preserves_real_dispatch_and_requires_explicit_next_action()
-> TestResult {
    let mut host = CrashableHarness::start(true)?;
    let worktree = host.temp_root().join("objective-worktree");
    create_worktree(host.workspace_dir(), &worktree, "test/objective-restart")?;
    let token = host.pair_client("objective-owner", None).await?;
    let mut ws = host.connect_ws(&token).await?;
    create_project(&mut ws, PROJECT, "Objective restart", host.workspace_dir()).await?;
    install_editors(
        &mut ws,
        &[(
            "edit-objective",
            "fs.mkdirSync('src', { recursive: true }); fs.writeFileSync('src/ok.ts', 'agent');",
        )],
    )
    .await?;
    let (card, revision) = setup_spec_approved_card_with_model(
        &mut ws,
        PROJECT,
        &worktree,
        "Bounded scripted run",
        vec![],
        vec![],
        editor_model("edit-objective"),
    )
    .await?;
    let plan = valid_plan_update_payload(
        &card,
        revision,
        valid_plan_tasks(),
        json!([]),
        json!([{"criterionId":"AC-1","method":"manual","procedure":"Inspect local fixture"},{"criterionId":"AC-2","method":"manual","procedure":"Inspect local fixture"}]),
    );
    let plan = ws
        .call_ok(&next_id("plan"), "workflowBoard.updatePlan", plan)
        .await?;
    ws.call_ok(
        &next_id("approve"),
        "workflowBoard.approvePlan",
        json!({"cardId":card,"expectedRevision":plan["revision"]}),
    )
    .await?;
    let stream = subscribe_board(&mut ws).await?;
    let authorized=ws.call_ok(&next_id("authorize"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"authorize","objectiveId":OBJECTIVE,"cardIds":[card],"maxDispatches":1}})).await?;
    assert_eq!(authorized["status"], "running");
    let blocked = await_blocker(&mut ws, &stream).await?;
    assert!(
        blocked["blocker"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(blocked["actor"], authorized["actor"]);
    assert_eq!(blocked["tasks"], authorized["tasks"]);
    assert_eq!(blocked["maxDispatches"], 1);
    assert!(!serde_json::to_string(&blocked)?.contains("sessionId"));
    let persisted = dispatch_identity(&host)?;
    assert_eq!(persisted["objectiveActor"], authorized["actor"]);
    assert!(
        persisted["authoritySessionId"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    let projection = thread_projection(&mut ws, &persisted["threadId"]).await?;
    let runs = projection["runs"]
        .as_array()
        .ok_or("actual provider runs")?;
    assert_eq!(
        runs.len(),
        1,
        "one real provider turn must have been accepted"
    );
    assert!(matches!(
        runs[0]["status"].as_str(),
        Some("completed" | "failed" | "interrupted")
    ));
    let workflow = ws
        .call_ok(
            &next_id("workflow"),
            "workflows.get",
            json!({"runId":persisted["workflowRunId"]}),
        )
        .await?;
    assert_eq!(workflow["run"]["runId"], persisted["workflowRunId"]);
    drop(ws);
    host.restart_server()?;
    let mut ws = host.connect_ws(&token).await?;
    let recovered = ws
        .call_ok(
            &next_id("get-objective"),
            "workflowBoard.getExecutionObjective",
            json!({"projectId":PROJECT}),
        )
        .await?;
    assert_eq!(
        recovered, blocked,
        "restart cannot renew authority or silently resume blocked scope"
    );
    assert_eq!(dispatch_identity(&host)?, persisted);
    assert_eq!(
        provider_run_identity(&thread_projection(&mut ws, &persisted["threadId"]).await?)?,
        provider_run_identity(&projection)?
    );
    let stream = subscribe_board(&mut ws).await?;
    let resumed=ws.call_ok(&next_id("resume"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":recovered["revision"],"status":"running"}})).await?;
    assert_eq!(resumed["actor"], authorized["actor"]);
    let stopped = await_blocker(&mut ws, &stream).await?;
    assert_eq!(stopped["blocker"], blocked["blocker"]);
    assert_eq!(
        dispatch_identity(&host)?,
        persisted,
        "explicit resume cannot duplicate the durable reservation or Execute run"
    );
    assert_eq!(
        provider_run_identity(&thread_projection(&mut ws, &persisted["threadId"]).await?)?,
        provider_run_identity(&projection)?
    );
    ws.interrupt(&stream).await?;
    Ok(())
}

async fn subscribe_board(ws: &mut OpaqueWsClient) -> TestResult<String> {
    let stream = next_id("objective-board");
    ws.subscribe(
        &stream,
        "workflowBoard.subscribe",
        json!({"projectId":PROJECT}),
    )
    .await?;
    ws.next_chunk_for(&stream).await?;
    Ok(stream)
}

async fn await_blocker(ws: &mut OpaqueWsClient, stream: &str) -> TestResult<Value> {
    loop {
        ws.next_chunk_for(stream).await?;
        let value = ws
            .call_ok(
                &next_id("objective-state"),
                "workflowBoard.getExecutionObjective",
                json!({"projectId":PROJECT}),
            )
            .await?;
        if value["status"] == "blocked" {
            return Ok(value);
        }
        assert_eq!(
            value["status"], "running",
            "bounded two-task scope must stop after its first dispatch"
        );
    }
}

async fn thread_projection(ws: &mut OpaqueWsClient, thread: &Value) -> TestResult<Value> {
    ws.call_ok(
        &next_id("thread-proof"),
        "orchestration.getThreadProjection",
        json!({"threadId":thread}),
    )
    .await
}

fn provider_run_identity(projection: &Value) -> TestResult<Value> {
    let mut runs = projection["runs"]
        .as_array()
        .ok_or("provider runs")?
        .clone();
    for run in &mut runs {
        // Checkpoint references may materialize after terminal execution without dispatching another turn.
        run.as_object_mut()
            .ok_or("provider run")?
            .remove("checkpointId");
    }
    Ok(Value::Array(runs))
}

fn dispatch_identity(host: &CrashableHarness) -> TestResult<Value> {
    let conn = host.open_db_readonly()?;
    let mut query=conn.prepare("SELECT d.sequence,d.card_id,d.task_id,d.stable_launch_key,d.state,s.id,s.thread_id,s.workflow_run_id,s.status FROM workflow_objective_dispatches d JOIN workflow_board_stage_runs s ON s.stable_launch_key=d.stable_launch_key WHERE d.objective_id=?1 ORDER BY d.sequence")?;
    let rows=query.query_map([OBJECTIVE],|row|Ok(json!({"sequence":row.get::<_,u64>(0)?,"cardId":row.get::<_,String>(1)?,"taskId":row.get::<_,String>(2)?,"stableLaunchKey":row.get::<_,String>(3)?,"reservationState":row.get::<_,String>(4)?,"stageRunId":row.get::<_,String>(5)?,"threadId":row.get::<_,String>(6)?,"workflowRunId":row.get::<_,String>(7)?,"stageStatus":row.get::<_,String>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(
        rows.len(),
        1,
        "exactly one reservation is linked to one real Execute run"
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_objective_dispatches WHERE objective_id=?1",
            [OBJECTIVE],
            |row| row.get::<_, u64>(0)
        )?,
        1
    );
    assert!(matches!(
        rows[0]["stageStatus"].as_str(),
        Some("completed" | "failed" | "interrupted")
    ));
    let snapshot: String = conn.query_row(
        "SELECT snapshot_json FROM workflow_execution_objectives WHERE objective_id=?1",
        [OBJECTIVE],
        |row| row.get(0),
    )?;
    let snapshot: Value = serde_json::from_str(&snapshot)?;
    let mut identity = rows[0].clone();
    identity["objectiveActor"] = snapshot["actor"].clone();
    identity["authoritySessionId"] = snapshot["sessionId"].clone();
    identity["objectiveEnvironmentId"] = snapshot["environmentId"].clone();
    identity["objectiveBaselineId"] = snapshot["baselineId"].clone();
    identity["frozenTaskScope"] = snapshot["tasks"].clone();
    identity["frozenCheckouts"] = snapshot["checkoutBindings"].clone();
    Ok(identity)
}
