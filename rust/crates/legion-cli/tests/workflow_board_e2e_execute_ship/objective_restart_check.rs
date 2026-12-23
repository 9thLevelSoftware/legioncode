use super::super::{
    support::{CrashableHarness, next_id},
    support_board::{create_project, setup_spec_approved_card_with_model},
    support_m3_mocks::{editor_model, install_editors, valid_plan_update_payload},
};
use super::{
    OBJECTIVE, PROJECT, dispatch_identity, provider_run_identity, subscribe_board,
    thread_projection,
};
use crate::workflow_board_e2e::{
    TestResult, git_fixtures::create_worktree, ws_rpc::OpaqueWsClient,
};
use serde_json::{Value, json};
use std::{fs, io, path::Path};
use tokio::io::{AsyncBufReadExt, BufReader};

const CHECK: &str = "CHECK-HOLD";
const SCRIPT: &str = r"const net = require('node:net');
const socket = net.connect({host:'127.0.0.1',port:Number(process.argv[2])});
socket.on('connect',()=>socket.write(JSON.stringify({event:'check-started',pid:process.pid})+'\n'));
socket.on('end',()=>process.exit(0));
socket.on('close',()=>process.exit(0));
socket.on('error',()=>process.exit(2));
";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_flight_automatic_check_restart_keeps_exact_claim_and_never_respawns_on_resume()
-> TestResult {
    let mut host = CrashableHarness::start(true)?;
    let receiver = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    receiver.set_nonblocking(true)?;
    let probe = receiver.try_clone()?;
    let port = receiver.local_addr()?.port();
    let receiver = tokio::net::TcpListener::from_std(receiver)?;
    let root = host.temp_root().join("automatic-check-worktree");
    create_worktree(host.workspace_dir(), &root, "test/automatic-check-restart")?;
    fs::write(root.join("hold-check.cjs"), SCRIPT)?;
    let token = host.pair_client("automatic-check-owner", None).await?;
    let mut ws = host.connect_ws(&token).await?;
    create_project(
        &mut ws,
        PROJECT,
        "In-flight automatic check restart",
        host.workspace_dir(),
    )
    .await?;
    let card = approve_check_card(&mut ws, &root, port).await?;
    let mut monitor = host.connect_ws(&token).await?;
    let signal_stream = subscribe_board(&mut monitor).await?;
    let authorized = ws.call_ok(&next_id("check-authorize"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"authorize","objectiveId":OBJECTIVE,"cardIds":[card],"maxDispatches":1,"verification":{"cardId":card,"checkId":CHECK,"automatic":true}}})).await?;
    let (socket, started) = await_started_check(&receiver, monitor, &signal_stream).await?;
    eprintln!("AUTOMATIC_CHECK_PHASE child-started pid={}", started["pid"]);
    let claimed = exact_claim(&host)?;
    assert!(claimed["verification"]["dispatchClaim"].is_object());
    let receipt = claimed["verification"]["dispatchClaim"]["receiptId"]
        .as_str()
        .ok_or("claimed receipt ID")?
        .to_owned();
    assert_no_receipt(&host, &receipt)?;
    let execute = dispatch_identity(&host)?;
    let provider = thread_projection(&mut ws, &execute["threadId"]).await?;
    assert_eq!(
        provider["runs"].as_array().ok_or("real Replay run")?.len(),
        1
    );
    eprintln!("AUTOMATIC_CHECK_PHASE stopping-owned-host");
    host.stop_server();
    eprintln!("AUTOMATIC_CHECK_PHASE owned-host-stopped");
    drop(socket);
    drop(ws);
    assert_eq!(
        exact_claim(&host)?,
        claimed,
        "host interruption cannot invent settlement or new authority"
    );
    assert_no_receipt(&host, &receipt)?;
    host.restart_server()?;
    let mut ws = host.connect_ws(&token).await?;
    let stream = subscribe_board(&mut ws).await?;
    let blocked = await_uncertain_without_child(&mut ws, &stream, &receiver).await?;
    assert_scope(&blocked, &authorized);
    assert_eq!(exact_claim(&host)?, claimed);
    assert_eq!(dispatch_identity(&host)?, execute);
    assert_eq!(
        provider_run_identity(&thread_projection(&mut ws, &execute["threadId"]).await?)?,
        provider_run_identity(&provider)?
    );
    ws.call_ok(&next_id("check-resume"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":blocked["revision"],"status":"running"}})).await?;
    let stopped = await_uncertain_without_child(&mut ws, &stream, &receiver).await?;
    assert_scope(&stopped, &authorized);
    assert_eq!(stopped["blocker"], blocked["blocker"]);
    assert_eq!(
        exact_claim(&host)?,
        claimed,
        "resume cannot replace the exact in-flight check claim"
    );
    assert_eq!(dispatch_identity(&host)?, execute);
    assert_no_receipt(&host, &receipt)?;
    assert_no_second_child(&probe)?;
    eprintln!(
        "AUTOMATIC_CHECK_RESTART_PROOF objective={} claimedReceipt={} realCheckPid={} executeRun={} status=blocked unchangedClaim=true secondChildAtProcessedResumeBarrier=false; actual host-kill boundary, loopback-only receiver-closed fixture, scripted agent without semantic/model acceptance",
        OBJECTIVE, receipt, started["pid"], execute["stageRunId"]
    );
    ws.interrupt(&stream).await?;
    Ok(())
}

async fn await_started_check(
    receiver: &tokio::net::TcpListener,
    mut monitor: OpaqueWsClient,
    stream: &str,
) -> TestResult<(BufReader<tokio::net::TcpStream>, Value)> {
    tokio::select! {
        started = accept_started_check(receiver) => started,
        stopped = await_unexpected_stop(&mut monitor,stream) => Err(format!("Objective stopped before the actual check child signal: {}",stopped?).into()),
    }
}
async fn accept_started_check(
    receiver: &tokio::net::TcpListener,
) -> TestResult<(BufReader<tokio::net::TcpStream>, Value)> {
    let (socket, remote) = receiver.accept().await?;
    assert!(remote.ip().is_loopback());
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let started: Value = serde_json::from_str(&line)?;
    assert_eq!(started["event"], "check-started");
    assert!(started["pid"].as_u64().is_some_and(|pid| pid > 0));
    Ok((socket, started))
}
async fn await_unexpected_stop(ws: &mut OpaqueWsClient, stream: &str) -> TestResult<Value> {
    loop {
        let state = ws
            .call_ok(
                &next_id("pre-signal-objective"),
                "workflowBoard.getExecutionObjective",
                json!({"projectId":PROJECT}),
            )
            .await?;
        if state["status"] != "running" {
            return Ok(state);
        }
        ws.next_chunk_for(stream).await?;
    }
}
async fn await_uncertain_without_child(
    ws: &mut OpaqueWsClient,
    stream: &str,
    receiver: &tokio::net::TcpListener,
) -> TestResult<Value> {
    tokio::select! {
        state = await_uncertain(ws,stream) => state,
        second = receiver.accept() => {
            let (_socket,_) = second?;
            Err("A second check child connected instead of retaining the uncertain claimed outcome".into())
        }
    }
}

async fn approve_check_card(ws: &mut OpaqueWsClient, root: &Path, port: u16) -> TestResult<String> {
    install_editors(
        ws,
        &[(
            "edit-proof",
            "fs.mkdirSync('src', { recursive: true }); fs.writeFileSync('src/proof.txt', 'proof');",
        )],
    )
    .await?;
    let (card, revision) = setup_spec_approved_card_with_model(
        ws,
        PROJECT,
        root,
        "Owned automatic check",
        vec![],
        vec!["hold-check.cjs"],
        editor_model("edit-proof"),
    )
    .await?;
    let plan = valid_plan_update_payload(
        &card,
        revision,
        json!([{"taskId":"CHECK-PREDECESSOR","title":"Bounded scripted predecessor","filesAllowed":["src/proof.txt"],"testingMethod":"existing-checks"}]),
        json!([{"id":CHECK,"argv":["node","hold-check.cjs",port.to_string()],"description":"Signal owned loopback receiver and wait until it closes"}]),
        json!([{"criterionId":"AC-1","method":"manual","procedure":"Inspect isolated fixture"},{"criterionId":"AC-2","method":"manual","procedure":"Inspect isolated fixture"}]),
    );
    let updated = ws
        .call_ok(&next_id("check-plan"), "workflowBoard.updatePlan", plan)
        .await?;
    ws.call_ok(
        &next_id("check-plan-approve"),
        "workflowBoard.approvePlan",
        json!({"cardId":card,"expectedRevision":updated["revision"]}),
    )
    .await?;
    Ok(card)
}
async fn await_uncertain(ws: &mut OpaqueWsClient, stream: &str) -> TestResult<Value> {
    loop {
        let objective = ws
            .call_ok(
                &next_id("check-objective"),
                "workflowBoard.getExecutionObjective",
                json!({"projectId":PROJECT}),
            )
            .await?;
        if objective["status"] == "blocked" {
            assert!(
                objective["blocker"]
                    .as_str()
                    .is_some_and(|message| message.contains("Automatic verification")
                        && message.contains("automatic retry is disabled")),
                "{objective}"
            );
            return Ok(objective);
        }
        assert_eq!(
            objective["status"], "running",
            "in-flight automatic verification cannot become accepted evidence"
        );
        ws.next_chunk_for(stream).await?;
    }
}
fn assert_scope(current: &Value, authorized: &Value) {
    for field in [
        "objectiveId",
        "projectId",
        "environmentId",
        "baselineId",
        "actor",
        "tasks",
        "maxDispatches",
    ] {
        assert_eq!(current[field], authorized[field], "{field}");
    }
    assert!(
        current["verification"]
            .get("receiptId")
            .is_none_or(Value::is_null)
    );
}
fn exact_claim(host: &CrashableHarness) -> TestResult<Value> {
    let conn = host.open_db_readonly()?;
    let raw: String = conn.query_row(
        "SELECT snapshot_json FROM workflow_execution_objectives WHERE objective_id=?1",
        [OBJECTIVE],
        |row| row.get(0),
    )?;
    let value: Value = serde_json::from_str(&raw)?;
    Ok(
        json!({"verification":value["verification"],"actor":value["actor"],"sessionId":value["sessionId"],"environmentId":value["environmentId"],"tasks":value["tasks"],"checkoutBindings":value["checkoutBindings"]}),
    )
}
fn assert_no_receipt(host: &CrashableHarness, receipt: &str) -> TestResult {
    let conn = host.open_db_readonly()?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE id=?1",
            [receipt],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}
fn assert_no_second_child(receiver: &std::net::TcpListener) -> TestResult {
    receiver.set_nonblocking(true)?;
    match receiver.accept() {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
        Err(error) => Err(error.into()),
        Ok((_socket, _)) => {
            Err("A second automatic check child connected after uncertain resume".into())
        }
    }
}
