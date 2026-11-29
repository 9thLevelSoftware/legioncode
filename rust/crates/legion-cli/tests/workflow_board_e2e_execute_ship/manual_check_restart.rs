use super::super::{
    support::{CrashableHarness, next_id, run_git},
    support_board::{create_project, get_card, setup_approved_plan_card_with_checks},
};
use crate::workflow_board_e2e::{TestResult, ws_rpc::OpaqueWsClient};
use serde_json::{Value, json};
use std::{fs, io, path::Path};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

const PROJECT: &str = "manual-check-crash-owner";
const ISOLATED: &str = "manual-check-crash-isolated";
const CHECK: &str = "MANUAL-HOLD";
const SCRIPT: &str = r"const net=require('node:net');
if(process.argv[2]==='exit') process.exit(0);
const socket=net.connect(Number(process.argv[3]),'127.0.0.1');
socket.on('connect',()=>socket.write(JSON.stringify({event:'manual-check-started',pid:process.pid})+'\n'));
socket.setEncoding('utf8');let pending='';socket.on('data',data=>{pending+=data;let i;while((i=pending.indexOf('\n'))>=0){const nonce=pending.slice(0,i);pending=pending.slice(i+1);socket.write(JSON.stringify({event:'manual-check-alive',pid:process.pid,nonce})+'\n');}});
socket.on('end',()=>process.exit(0));socket.on('close',()=>process.exit(0));socket.on('error',()=>process.exit(2));
";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_planned_check_restart_quarantines_original_checkout_while_child_survives()
-> TestResult {
    let mut host = CrashableHarness::start(true)?;
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let probe = listener.try_clone()?;
    let port = listener.local_addr()?.port();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let isolated = host.temp_root().join("independent-clone");
    run_git(
        host.workspace_dir(),
        &[
            "clone",
            "--local",
            "--no-hardlinks",
            host.workspace_dir().to_str().ok_or("source path")?,
            isolated.to_str().ok_or("isolated path")?,
        ],
    )?;
    for root in [host.workspace_dir(), isolated.as_path()] {
        fs::write(root.join("hold-manual-check.cjs"), SCRIPT)?;
    }
    let token = host.pair_client("manual-check-crash-owner", None).await?;
    let mut ws = host.connect_ws(&token).await?;
    create_project(
        &mut ws,
        PROJECT,
        "Original mutable Check",
        host.workspace_dir(),
    )
    .await?;
    create_project(&mut ws, ISOLATED, "Independent mutable Check", &isolated).await?;
    let (owner, _) = card(
        &mut ws,
        PROJECT,
        host.workspace_dir(),
        json!(["node", "hold-manual-check.cjs", "hold", port.to_string()]),
    )
    .await?;
    let (fresh, _) = card(
        &mut ws,
        ISOLATED,
        &isolated,
        json!(["node", "hold-manual-check.cjs", "exit"]),
    )
    .await?;
    let input = check_request(&mut ws, &owner).await?;
    let mut running = host.connect_ws(&token).await?;
    let request_id = next_id("manual-start");
    let (socket, remote) = tokio::select! {
        connection=listener.accept()=>connection?,
        response=running.call_ok(&request_id,"workflowBoard.retryStep",input)=>return Err(format!("Manual Check returned before child signal: {response:?}").into()),
    };
    assert!(remote.ip().is_loopback());
    let mut socket = BufReader::new(socket);
    let started = read_signal(&mut socket).await?;
    assert_eq!(started["event"], "manual-check-started");
    let saved = claim(&host, &owner)?;
    assert_no_receipt(&host, &owner)?;
    let drains = host.stop_server_preserving_descendant_pipes();
    drop(running);
    drop(ws);
    host.restart_server()?;
    assert_alive(&mut socket, &started["pid"], "after-restart").await?;
    let mut ws = host.connect_ws(&token).await?;
    assert_denied(&mut ws, &host, &owner, &listener).await?;
    assert_eq!(claim(&host, &owner)?, saved);
    assert_alive(&mut socket, &started["pid"], "after-denial").await?;
    run_isolated(&mut ws, &host, &fresh, &saved).await?;
    drop(ws);
    host.restart_server()?;
    assert_eq!(claim(&host, &owner)?, saved);
    assert_no_receipt(&host, &owner)?;
    assert_alive(&mut socket, &started["pid"], "after-second-restart").await?;
    match probe.accept() {
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
        other => {
            return Err(format!(
                "Unexpected second Check child at completed request barrier: {other:?}"
            )
            .into());
        }
    }
    drop(socket);
    for drain in drains {
        drain.join().map_err(|_| "original pipe drain")?;
    }
    eprintln!(
        "MANUAL_CHECK_CRASH_QUARANTINE_PROOF originalPid={} originalClaim={} exactClaimUnchanged=true sameCheckoutCheckAndExecuteDenied=true isolatedClonePassed=true noSecondChild=true; actual Unix host loss, inert argv fixture, no Objective or paid provider",
        started["pid"], saved["claimId"]
    );
    Ok(())
}
async fn card(
    ws: &mut OpaqueWsClient,
    project: &str,
    root: &Path,
    argv: Value,
) -> TestResult<(String, i64)> {
    setup_approved_plan_card_with_checks(ws,project,root,"Manual Check quarantine",vec![json!({"id":CHECK,"argv":argv,"description":"Owned disposable native Check"})],json!([{"criterionId":"AC-1","method":"manual","procedure":"Inspect bounded native fixture"},{"criterionId":"AC-2","method":"manual","procedure":"Inspect isolated source"}])).await
}
async fn check_request(ws: &mut OpaqueWsClient, card: &str) -> TestResult<Value> {
    let detail = get_card(ws, card).await?;
    Ok(
        json!({"cardId":card,"expectedRevision":detail["revision"],"stepKind":"check","targetId":CHECK}),
    )
}
async fn read_signal(socket: &mut BufReader<tokio::net::TcpStream>) -> TestResult<Value> {
    let mut line = String::new();
    assert!(
        socket.read_line(&mut line).await? > 0,
        "original child exited"
    );
    Ok(serde_json::from_str(&line)?)
}
async fn assert_alive(
    socket: &mut BufReader<tokio::net::TcpStream>,
    pid: &Value,
    nonce: &str,
) -> TestResult {
    socket
        .get_mut()
        .write_all(format!("{nonce}\n").as_bytes())
        .await?;
    assert_eq!(
        read_signal(socket).await?,
        json!({"event":"manual-check-alive","pid":pid,"nonce":nonce})
    );
    Ok(())
}
fn claim(host: &CrashableHarness, card: &str) -> TestResult<Value> {
    let conn = host.open_db_readonly()?;
    let (id,checkout,raw):(String,String,String)=conn.query_row("SELECT claim_id,checkout_digest,record_json FROM workflow_board_planned_check_claims WHERE card_id=?1 AND phase='claimed'",[card],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    Ok(
        json!({"claimId":id,"checkoutDigest":checkout,"record":serde_json::from_str::<Value>(&raw)?}),
    )
}
fn assert_no_receipt(host: &CrashableHarness, card: &str) -> TestResult {
    let count: i64 = host.open_db_readonly()?.query_row(
        "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
        [card],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}
fn dispatch_counts(host: &CrashableHarness) -> TestResult<(i64, i64, i64)> {
    let c = host.open_db_readonly()?;
    Ok((c.query_row("SELECT COUNT(*) FROM workflow_board_planned_check_claims",[],|r|r.get(0))?,c.query_row("SELECT COUNT(*) FROM workflow_board_stage_runs WHERE stage='execute'",[],|r|r.get(0))?,c.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type IN ('provider-turn.start','provider-turn.restart')",[],|r|r.get(0))?))
}
async fn assert_denied(
    ws: &mut OpaqueWsClient,
    host: &CrashableHarness,
    card: &str,
    listener: &tokio::net::TcpListener,
) -> TestResult {
    let before = dispatch_counts(host)?;
    let revision_before = get_card(ws, card).await?["revision"].clone();
    let input = check_request(ws, card).await?;
    let request_id = next_id("quarantined-check");
    let rejected = tokio::select! {
        response=ws.call_unary(&request_id,"workflowBoard.retryStep",input)=>response?,
        second=listener.accept()=>return Err(format!("Quarantined checkout launched a second Check child: {second:?}").into()),
    };
    assert_quarantine(&serde_json::to_value(rejected)?);
    let detail = get_card(ws, card).await?;
    assert_eq!(
        detail["revision"], revision_before,
        "denied retry must not mutate the card before quarantine admission"
    );
    let rejected=ws.call_unary(&next_id("quarantined-execute"),"workflowBoard.startStage",json!({"cardId":card,"expectedRevision":detail["revision"],"stage":"execute","taskId":"TSK-1"})).await?;
    assert_quarantine(&serde_json::to_value(rejected)?);
    assert_eq!(dispatch_counts(host)?, before);
    assert_eq!(
        get_card(ws, card).await?["revision"],
        revision_before,
        "denied Execute must not mutate card revision"
    );
    assert_no_receipt(host, card)?;
    Ok(())
}
fn assert_quarantine(exit: &Value) {
    assert_eq!(exit["_tag"], "Failure", "{exit}");
    assert!(exit.to_string().contains("checkout"), "{exit}");
}
async fn run_isolated(
    ws: &mut OpaqueWsClient,
    host: &CrashableHarness,
    card: &str,
    original: &Value,
) -> TestResult {
    let input = check_request(ws, card).await?;
    let result = ws
        .call_ok(&next_id("isolated-check"), "workflowBoard.retryStep", input)
        .await?;
    assert!(
        result["card"]["checkReceipts"]
            .as_array()
            .is_some_and(|rows| rows
                .iter()
                .any(|r| r["checkId"] == CHECK && r["status"] == "passed")),
        "{result}"
    );
    let conn = host.open_db_readonly()?;
    let (checkout, phase): (String, String) = conn.query_row(
        "SELECT checkout_digest,phase FROM workflow_board_planned_check_claims WHERE card_id=?1",
        [card],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_ne!(checkout, original["checkoutDigest"]);
    assert_eq!(phase, "settled");
    Ok(())
}
