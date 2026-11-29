use super::super::{
    support::{CrashableHarness, next_id},
    support_board::create_project,
    support_m3_mocks::valid_plan_update_payload,
};
use super::{OBJECTIVE, PROJECT, await_blocker, subscribe_board, thread_projection};
use crate::workflow_board_e2e::{
    TestResult, git_fixtures::create_worktree, ws_rpc::OpaqueWsClient,
};
use serde_json::{Value, json};
use std::{fs, io, path::Path};
#[cfg(unix)]
use tokio::io::AsyncWriteExt as _;
use tokio::io::{AsyncBufReadExt, BufReader};
const COMPETITOR_PROJECT: &str = "restart-resource-competitor";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_flight_provider_restart_preserves_exact_attempt_without_duplicate_launch() -> TestResult
{
    prove_provider_restart(false).await
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepted_prompt_before_ack_restart_never_duplicates_work() -> TestResult {
    prove_provider_restart(true).await
}

async fn prove_provider_restart(pre_ack: bool) -> TestResult {
    let mut host = CrashableHarness::start(true)?;
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let probe = listener.try_clone()?;
    let port = listener.local_addr()?.port();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let (token, mut ws, card, competitor) = prepare_cards(&host, port).await?;
    if pre_ack {
        hold_before_ack(host.temp_root())?;
    }
    let mut monitor = host.connect_ws(&token).await?;
    let monitor_stream = subscribe_board(&mut monitor).await?;
    let authorized = ws.call_ok(&next_id("authorize"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"authorize","objectiveId":OBJECTIVE,"cardIds":[card],"maxDispatches":1}})).await?;
    let (socket, remote) = tokio::select! {
        connection=listener.accept()=>connection?,
        blocked=await_blocker(&mut monitor,&monitor_stream)=>return Err(format!("Objective blocked before local provider signal: {}",blocked?).into()),
    };
    eprintln!("PROVIDER_INTERRUPTION_PHASE local-child-connected");
    assert!(remote.ip().is_loopback());
    let mut socket = BufReader::new(socket);
    let signal = read_acceptance(&mut socket, pre_ack).await?;
    let identity = exact_identity(&host)?;
    let run_id = assert_initial_run(&mut ws, &identity).await?;
    if pre_ack {
        assert_pre_ack(&host, &identity)?;
    }
    eprintln!("PROVIDER_INTERRUPTION_PHASE nonterminal-persisted stopping-owned-host");
    #[cfg(unix)]
    let drains = host.stop_server_preserving_descendant_pipes();
    #[cfg(windows)]
    {
        host.stop_server();
        drop(socket);
    }
    drop(ws);
    host.restart_server()?;
    eprintln!("PROVIDER_INTERRUPTION_PHASE restarted-owned-host");
    #[cfg(unix)]
    assert_surviving_writer(&mut socket, &signal["pid"], "after-restart").await?;
    let mut ws = host.connect_ws(&token).await?;
    let stream = subscribe_board(&mut ws).await?;
    let blocked = ws
        .call_ok(
            &next_id("restart-state"),
            "workflowBoard.getExecutionObjective",
            json!({"projectId":PROJECT}),
        )
        .await?;
    assert_eq!(blocked["status"], "blocked");
    assert_process_loss(&blocked, &run_id);
    assert_scope(&blocked, &authorized);
    assert_identity(&host, &identity)?;
    assert_run(&mut ws, &identity["threadId"], &run_id).await?;
    ws.call_ok(&next_id("resume"),"workflowBoard.applyExecutionObjectiveCommand",json!({"projectId":PROJECT,"action":{"type":"setStatus","objectiveId":OBJECTIVE,"expectedRevision":blocked["revision"],"status":"running"}})).await?;
    let stopped = without_second_child(&mut ws, &stream, &listener).await?;
    assert_scope(&stopped, &authorized);
    assert_eq!(stopped["status"], "blocked");
    assert_process_loss(&stopped, &run_id);
    assert!(
        stopped["blocker"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert_identity(&host, &identity)?;
    assert_run(&mut ws, &identity["threadId"], &run_id).await?;
    assert_competitor_denied(&mut ws, &host, &competitor).await?;
    if pre_ack {
        assert_pre_ack(&host, &identity)?;
        eprintln!(
            "F_T03_PRE_ACK_PROOF acceptedPrompts=1 savedResumeCursors=0 providerInitMarker=absent coldRestart=true duplicateChildren=0 duplicateRuns=0 blocker={}",
            stopped["blocker"]
        );
    }
    #[cfg(unix)]
    {
        assert_surviving_writer(&mut socket, &signal["pid"], "after-conflict").await?;
        drop(socket);
        for drain in drains {
            drain.join().map_err(|_| "server pipe drain panicked")?;
        }
    }
    probe.set_nonblocking(true)?;
    match probe.accept() {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
        result => {
            return Err(format!(
                "Unexpected provider connection at processed resume barrier: {result:?}"
            )
            .into());
        }
    }
    eprintln!(
        "IN_FLIGHT_PROVIDER_RESTART_PROOF objective={} providerPid={} thread={} workflow={} run={} status=blocked reservations=1 noSecondChildAtProcessedResumeBarrier=true; inert local Claude-protocol shim, not real Claude/model behavior",
        OBJECTIVE, signal["pid"], identity["threadId"], identity["workflowRunId"], run_id
    );
    ws.interrupt(&stream).await?;
    Ok(())
}

async fn prepare_cards(
    host: &CrashableHarness,
    port: u16,
) -> TestResult<(String, OpaqueWsClient, String, String)> {
    let worktree = host.temp_root().join("provider-in-flight");
    create_worktree(host.workspace_dir(), &worktree, "test/provider-in-flight")?;
    let launcher = write_shim(host.temp_root(), port)?;
    let token = host
        .pair_client("provider-interruption-owner", None)
        .await?;
    let mut ws = host.connect_ws(&token).await?;
    ws.call_ok(&next_id("provider-config"), "server.updateSettings", json!({"patch":{"workflowsEnabled":true,"providerInstances":{"inert-held-provider":{"driver":"claudeAgent","enabled":true,"config":{"binaryPath":launcher}}}}})).await?;
    create_project(
        &mut ws,
        PROJECT,
        "Preterminal provider interruption",
        host.workspace_dir(),
    )
    .await?;
    let card = approve_card(&mut ws, PROJECT, &worktree).await?;
    let competitor_root = host.temp_root().join("resource-competitor");
    create_worktree(
        host.workspace_dir(),
        &competitor_root,
        "test/resource-competitor",
    )?;
    create_project(
        &mut ws,
        COMPETITOR_PROJECT,
        "Independent resource competitor",
        &competitor_root,
    )
    .await?;
    let competitor = approve_card(&mut ws, COMPETITOR_PROJECT, &competitor_root).await?;
    Ok((token, ws, card, competitor))
}

fn write_shim(root: &Path, port: u16) -> TestResult<String> {
    let script = root.join("held-provider.cjs");
    fs::write(
        &script,
        format!(
            r"const net=require('node:net');
process.stdin.resume();
console.log(JSON.stringify({{type:'system',subtype:'init',session_id:'inert-held-session'}}));
console.log(JSON.stringify({{type:'assistant',message:{{id:'inert-held-message',role:'assistant',content:[{{type:'text',text:'Inert fixture awaiting host interruption; no result emitted.'}}]}}}}));
const socket=net.connect({{host:'127.0.0.1',port:{port}}});
socket.on('connect',()=>socket.write(JSON.stringify({{event:'provider-held-before-result',pid:process.pid}})+'\n'));
socket.setEncoding('utf8');let pending='';socket.on('data',data=>{{pending+=data;let i;while((i=pending.indexOf('\n'))>=0){{const nonce=pending.slice(0,i);pending=pending.slice(i+1);socket.write(JSON.stringify({{event:'writer-alive',pid:process.pid,nonce}})+'\n');}}}});
socket.on('end',()=>process.exit(0));socket.on('close',()=>process.exit(0));socket.on('error',()=>process.exit(2));
"
        ),
    )?;
    #[cfg(windows)]
    {
        let launcher = root.join("held-provider.cmd");
        fs::write(
            &launcher,
            format!("@echo off\r\nnode \"{}\" %*\r\n", script.display()),
        )?;
        Ok(launcher.to_string_lossy().into_owned())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let launcher = root.join("held-provider");
        fs::write(
            &launcher,
            format!("#!/bin/sh\nexec node \"{}\" \"$@\"\n", script.display()),
        )?;
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755))?;
        Ok(launcher.to_string_lossy().into_owned())
    }
}

async fn approve_card(
    ws: &mut OpaqueWsClient,
    project: &str,
    worktree: &Path,
) -> TestResult<String> {
    let card=ws.call_ok(&next_id("create"),"workflowBoard.createCard",json!({"projectId":project,"title":"Inert provider interruption","workspaceStrategy":{"type":"existing_worktree","worktreePath":worktree},"modelSelection":{"instanceId":"inert-held-provider","model":"claude-sonnet-4-5"},"runtimeMode":"auto-accept-edits"})).await?;
    let id = card["cardId"].as_str().ok_or("cardId")?.to_owned();
    let spec=ws.call_ok(&next_id("spec"),"workflowBoard.updateSpec",json!({"cardId":id,"expectedRevision":card["revision"],"brief":"Observe one inert provider attempt without terminal callback","acceptanceCriteria":[{"id":"AC-1","text":"Attempt remains attributable"}]})).await?;
    let approved = ws
        .call_ok(
            &next_id("approve-spec"),
            "workflowBoard.approveSpec",
            json!({"cardId":id,"expectedRevision":spec["revision"]}),
        )
        .await?;
    let mut payload = valid_plan_update_payload(
        &id,
        approved["revision"].as_i64().ok_or("revision")?,
        json!([{"taskId":"HELD-TASK","title":"Inert held fixture","filesAllowed":["src/proof.txt"],"testingMethod":"existing-checks"}]),
        json!([]),
        json!([{"criterionId":"AC-1","method":"manual","procedure":"Inspect attempt attribution"}]),
    );
    payload["exclusiveResources"] =
        json!([{"taskId":"HELD-TASK","kind":"sharedSchema","key":"restart-writer-proof"}]);
    let plan = ws
        .call_ok(&next_id("plan"), "workflowBoard.updatePlan", payload)
        .await?;
    ws.call_ok(
        &next_id("approve-plan"),
        "workflowBoard.approvePlan",
        json!({"cardId":id,"expectedRevision":plan["revision"]}),
    )
    .await?;
    Ok(id)
}

fn exact_identity(host: &CrashableHarness) -> TestResult<Value> {
    let conn = host.open_db_readonly()?;
    let count: u64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_objective_dispatches WHERE objective_id=?1",
        [OBJECTIVE],
        |row| row.get(0),
    )?;
    assert_eq!(count, 1);
    let mut identity=conn.query_row("SELECT d.sequence,d.card_id,d.task_id,d.stable_launch_key,s.id,s.thread_id,s.workflow_run_id,s.status FROM workflow_objective_dispatches d JOIN workflow_board_stage_runs s ON s.stable_launch_key=d.stable_launch_key WHERE d.objective_id=?1",[OBJECTIVE],|row|Ok(json!({"sequence":row.get::<_,u64>(0)?,"cardId":row.get::<_,String>(1)?,"taskId":row.get::<_,String>(2)?,"stableLaunchKey":row.get::<_,String>(3)?,"stageRunId":row.get::<_,String>(4)?,"threadId":row.get::<_,String>(5)?,"workflowRunId":row.get::<_,String>(6)?,"stageStatus":row.get::<_,String>(7)?})))?;
    let raw: String = conn.query_row(
        "SELECT snapshot_json FROM workflow_execution_objectives WHERE objective_id=?1",
        [OBJECTIVE],
        |row| row.get(0),
    )?;
    let snapshot: Value = serde_json::from_str(&raw)?;
    assert!(
        snapshot["processOwners"]
            .as_object()
            .is_some_and(|owners| owners.len() == 1)
    );
    identity["processOwners"] = snapshot["processOwners"].clone();
    identity["authoritySessionId"] = snapshot["sessionId"].clone();
    Ok(identity)
}
fn assert_identity(host: &CrashableHarness, expected: &Value) -> TestResult {
    let actual = exact_identity(host)?;
    assert_eq!(&actual, expected);
    Ok(())
}
async fn assert_run(ws: &mut OpaqueWsClient, thread: &Value, id: &Value) -> TestResult {
    let projection = thread_projection(ws, thread).await?;
    let runs = projection["runs"].as_array().ok_or("provider runs")?;
    assert_eq!(runs.len(), 1);
    assert_eq!(&runs[0]["id"], id);
    assert!(!matches!(
        runs[0]["status"].as_str(),
        Some("completed" | "failed" | "interrupted" | "cancelled")
    ));
    Ok(())
}
fn assert_process_loss(objective: &Value, run: &Value) {
    let blocker = objective["blocker"].as_str().expect("process-loss blocker");
    assert!(blocker.contains("Host process changed"));
    assert!(blocker.contains(run.as_str().expect("provider run ID")));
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
    assert!(!current.to_string().contains("sessionId"));
}
async fn without_second_child(
    ws: &mut OpaqueWsClient,
    stream: &str,
    listener: &tokio::net::TcpListener,
) -> TestResult<Value> {
    tokio::select! {
        state=await_blocker(ws,stream)=>state,
        connection=listener.accept()=>Err(format!("Duplicate local provider connection: {:?}",connection?).into()),
    }
}

#[cfg(unix)]
async fn assert_surviving_writer(
    socket: &mut BufReader<tokio::net::TcpStream>,
    pid: &Value,
    nonce: &str,
) -> TestResult {
    socket
        .get_mut()
        .write_all(format!("{nonce}\n").as_bytes())
        .await?;
    let mut line = String::new();
    assert!(
        socket.read_line(&mut line).await? > 0,
        "original writer exited before {nonce}"
    );
    let response: Value = serde_json::from_str(&line)?;
    assert_eq!(
        response,
        json!({"event":"writer-alive","pid":pid,"nonce":nonce})
    );
    Ok(())
}
async fn assert_competitor_denied(
    ws: &mut OpaqueWsClient,
    host: &CrashableHarness,
    card: &str,
) -> TestResult {
    let detail = ws
        .call_ok(
            &next_id("competitor-detail"),
            "workflowBoard.getCard",
            json!({"projectId":COMPETITOR_PROJECT,"cardId":card}),
        )
        .await?;
    let effects_before = provider_effect_count(host)?;
    let exit=ws.call_unary(&next_id("conflicting-start"),"workflowBoard.startStage",json!({"cardId":card,"expectedRevision":detail["revision"],"stage":"execute","taskId":"HELD-TASK"})).await?;
    let encoded = serde_json::to_value(exit)?;
    assert!(
        encoded.to_string().contains("restart-writer-proof"),
        "{encoded}"
    );
    assert!(
        encoded.to_string().contains("contract_conflict"),
        "{encoded}"
    );
    let conn = host.open_db_readonly()?;
    let stages: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute'",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(
        provider_effect_count(host)?,
        effects_before,
        "rejected competitor must not enqueue provider work"
    );
    let reservations:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_stage_resource_reservations r JOIN workflow_board_stage_runs s ON s.id=r.stage_run_id WHERE s.card_id=?1",[card],|r|r.get(0))?;
    assert_eq!((stages, reservations), (0, 0));
    Ok(())
}

fn provider_effect_count(host: &CrashableHarness) -> TestResult<i64> {
    Ok(host.open_db_readonly()?.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type IN ('provider-turn.start','provider-turn.restart')", [], |row| row.get(0))?)
}

fn hold_before_ack(root: &Path) -> TestResult {
    let script = root.join("held-provider.cjs");
    let old = fs::read_to_string(&script)?;
    let start = old
        .find("const socket=net.connect")
        .ok_or("owned shim socket")?;
    let tail = &old[start..];
    let tail = tail.replace("event:'provider-held-before-result',pid:process.pid", "event:'prompt-accepted-before-ack',pid:process.pid,acceptedPrompts:1,promptSha256:require('node:crypto').createHash('sha256').update(line).digest('hex')");
    fs::write(
        script,
        format!(
            r"const net=require('node:net');
const readline=require('node:readline').createInterface({{input:process.stdin}});
let accepted=0;
readline.on('line',line=>{{
const request=JSON.parse(line);
if(request.type!=='user'||request.message.role!=='user'||!request.message.content)process.exit(3);
if(++accepted!==1)process.exit(4);
{tail}
}});
"
        ),
    )?;
    Ok(())
}

fn assert_pre_ack(host: &CrashableHarness, identity: &Value) -> TestResult {
    let conn = host.open_db_readonly()?;
    let thread = identity["threadId"].as_str().ok_or("original thread")?;
    let cursors: i64 = conn.query_row("SELECT COUNT(*) FROM provider_session_runtime WHERE thread_id=?1 AND resume_cursor_json IS NOT NULL AND resume_cursor_json!='null'", [thread], |row| row.get(0))?;
    let sessions: i64 = conn.query_row("SELECT COUNT(*) FROM orchestration_v2_projection_provider_sessions WHERE thread_id=?1 AND payload_json LIKE '%inert-held-session%'", [thread], |row| row.get(0))?;
    assert_eq!((cursors, sessions), (0, 0));
    Ok(())
}

async fn assert_initial_run(ws: &mut OpaqueWsClient, identity: &Value) -> TestResult<Value> {
    let thread = thread_projection(ws, &identity["threadId"]).await?;
    let runs = thread["runs"].as_array().ok_or("provider run projection")?;
    assert_eq!(runs.len(), 1);
    assert!(!matches!(
        runs[0]["status"].as_str(),
        Some("completed" | "failed" | "interrupted" | "cancelled")
    ));
    assert!(matches!(
        identity["stageStatus"].as_str(),
        Some("pending" | "running")
    ));
    Ok(runs[0]["id"].clone())
}

async fn read_acceptance(
    socket: &mut BufReader<tokio::net::TcpStream>,
    pre_ack: bool,
) -> TestResult<Value> {
    let mut line = String::new();
    assert!(socket.read_line(&mut line).await? > 0);
    let signal: Value = serde_json::from_str(&line)?;
    assert_eq!(
        signal["event"],
        if pre_ack {
            "prompt-accepted-before-ack"
        } else {
            "provider-held-before-result"
        }
    );
    if pre_ack {
        assert_eq!(signal["acceptedPrompts"], 1);
        assert_eq!(signal["promptSha256"].as_str().map(str::len), Some(64));
    }
    Ok(signal)
}
