//! Host restart & live WS/RPC integration tests for Project Workflow Board (M1.3).

#[path = "workflow_board_host/approval_provenance.rs"]
mod approval_provenance;
#[path = "workflow_board_host/cli_adoption.rs"]
mod cli_adoption;
#[path = "workflow_board_host/component_assurance.rs"]
mod component_assurance;
#[path = "workflow_board_host/decision_delegation.rs"]
mod decision_delegation;
#[path = "workflow_board_host/decision_revision.rs"]
mod decision_revision;
#[path = "support/ws_client.rs"]
mod ws_client;

use std::fs;
use std::path::Path;
use std::process::Command as StdCommand;
use std::time::{SystemTime, UNIX_EPOCH};

use legion_cli::serve::{RunningServer, ServeConfig, ServeMode, spawn_server};
use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session, revoke_session};
use legion_persistence::pairing_tokens::{
    IssuePairingTokenInput, STANDARD_CLIENT_SCOPES, issue_pairing_token_with_conn,
};
use legion_persistence::project_store::{
    CreateProjectInput, create_project, ensure_project_store_schema,
};
use legion_persistence::sqlite::SqliteStore;
use legion_protocol::rpc_codec::{
    ClientRpcFrame, RpcCauseReason, RpcExit, RpcId, ServerRpcFrame, decode_server_frames,
    encode_client_frame,
};
use serde_json::{Value, json};
use ws_client::WsTestClient;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn manual_observations_keep_authenticated_identity_and_reject_revoked_sessions() -> TestResult
{
    let tmp = tempfile::tempdir()?;
    let (server, mut client, mut agent) = start_product_host_fixture(tmp.path()).await?;
    let method = "workflowBoard.recordManualAcceptance";
    let denied = call_unary(&mut agent, "manual-agent-denied", method, json!({}))
        .await
        .expect_err("manual observations require a human client");
    assert!(denied.to_string().contains("client:interactive"));
    let created = call_unary(&mut client,"manual-card","workflowBoard.createCard",json!({"projectId":"proj-product","title":"Observed change","brief":"Inspect current output"})).await?;
    let card = created["cardId"].as_str().ok_or("card ID")?;
    let store = SqliteStore::open(&server.paths().db_path)?;
    store.connection().execute("INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,check_ids_json,procedure,status,updated_at) VALUES(?1,'AC-01','manual','[]','Inspect output','pending','now')",[card])?;
    let observed = call_unary(&mut client,"manual-observe",method,json!({"cardId":card,"expectedRevision":created["revision"],"criterionId":"AC-01","verdict":"pass","note":"Inspected current output"})).await?;
    assert_eq!(observed["observation"]["observedBy"], "product-reviewer");
    assert_eq!(store.connection().query_row("SELECT observed_by FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01'",[card],|row|row.get::<_,String>(0))?,"product-reviewer");
    let operator = issue_scoped_session(
        store.connection(),
        IssueSessionInput {
            subject: Some("manual-observer".into()),
            scopes: vec!["orchestration:operate".into()],
            ..IssueSessionInput::default()
        },
    )?;
    let mut socket = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", operator.token),
    )
    .await?;
    assert!(revoke_session(store.connection(), &operator.session_id)?);
    let revoked = call_unary(&mut socket,"manual-revoked",method,json!({"cardId":card,"expectedRevision":observed["revision"],"criterionId":"AC-01","verdict":"fail","note":"A revoked session cannot alter evidence"})).await.expect_err("a connected but revoked session cannot record evidence");
    assert!(
        revoked
            .to_string()
            .contains("observation session no longer grants")
    );
    assert_eq!(store.connection().query_row("SELECT observed_by FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id='AC-01'",[card],|row|row.get::<_,String>(0))?,"product-reviewer");
    drop(store);
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn execution_objective_transport_requires_current_human_authority() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (server, mut client, mut agent) = start_product_host_fixture(tmp.path()).await?;
    let read = "workflowBoard.getExecutionObjective";
    let apply = "workflowBoard.applyExecutionObjectiveCommand";
    assert!(
        call_unary(
            &mut agent,
            "objective-read",
            read,
            json!({"projectId":"proj-product"})
        )
        .await?
        .is_null()
    );
    let denied = call_unary(&mut agent, "objective-agent", apply, json!({}))
        .await
        .expect_err("continuation authority is human only");
    assert!(denied.to_string().contains("client:interactive"));
    let invalid = call_unary(&mut client,"objective-invalid",apply,json!({"projectId":"proj-product","action":{"type":"authorize","objectiveId":"bounded","cardIds":[],"maxDispatches":1}})).await.expect_err("empty authority cannot create work");
    assert!(!invalid.to_string().contains("UnsupportedRpcMethod"));
    let store = SqliteStore::open(&server.paths().db_path)?;
    assert_eq!(
        store.connection().query_row(
            "SELECT COUNT(*) FROM workflow_execution_objectives",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    let snapshot = json!({"objectiveId":"history","projectId":"proj-product","environmentId":"test","baselineId":null,"actor":"operator","sessionId":"private-session","tasks":[{"cardId":"c","taskId":"t","contractDigest":"contract","approvalId":"approval","launchConfigDigest":"private-config"}],"maxDispatches":1,"checkoutBindings":{},"revision":1,"status":"cancelled","blocker":null});
    store.connection().execute("INSERT INTO workflow_execution_objectives(objective_id,project_id,status,snapshot_json) VALUES('history','proj-product','cancelled',?1)",[snapshot.to_string()])?;
    let projected = call_unary(
        &mut agent,
        "objective-projection",
        read,
        json!({"projectId":"proj-product"}),
    )
    .await?;
    assert_eq!(projected["objectiveId"], "history");
    assert!(projected.get("sessionId").is_none());
    assert!(projected.get("checkoutBindings").is_none());
    assert!(projected["tasks"][0].get("launchConfigDigest").is_none());
    let mut foreign = snapshot.clone();
    foreign["objectiveId"] = json!("foreign");
    foreign["projectId"] = json!("another-project");
    store.connection().execute("INSERT INTO workflow_execution_objectives(objective_id,project_id,status,snapshot_json) VALUES('foreign','another-project','cancelled',?1)",[foreign.to_string()])?;
    let cross=call_unary(&mut client,"objective-cross-project",apply,json!({"projectId":"proj-product","action":{"type":"setStatus","objectiveId":"foreign","expectedRevision":1,"status":"cancelled"}})).await.expect_err("objective ID cannot escape request project");
    assert!(cross.to_string().contains("another project or environment"));
    let operator = issue_scoped_session(
        store.connection(),
        IssueSessionInput {
            subject: Some("objective-operator".into()),
            scopes: vec!["orchestration:operate".into()],
            ..IssueSessionInput::default()
        },
    )?;
    let mut socket = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", operator.token),
    )
    .await?;
    assert!(revoke_session(store.connection(), &operator.session_id)?);
    let revoked=call_unary(&mut socket,"objective-revoked",apply,json!({"projectId":"proj-product","action":{"type":"authorize","objectiveId":"revoked","cardIds":[],"maxDispatches":1}})).await.expect_err("revoked socket cannot authorize objectives");
    assert!(
        revoked
            .to_string()
            .contains("current persisted human operate grant")
    );
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn init_git_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let st = StdCommand::new("git")
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(args)
            .status()
            .expect("git exec");
        assert!(st.success(), "git {args:?} failed");
    };
    run(&["init"]);
    run(&["config", "user.email", "test@legion.local"]);
    run(&["config", "user.name", "Legion Test"]);
    fs::write(dir.join("README.md"), "# Host Test Repo\n").expect("write readme");
    run(&["add", "."]);
    run(&["commit", "-m", "initial commit"]);
}

async fn spawn_srv(base: &Path, cwd: &Path) -> Result<RunningServer, Box<dyn std::error::Error>> {
    spawn_server(ServeConfig {
        base_dir: base.to_path_buf(),
        base_dir_is_explicit: true,
        port: 0,
        host: Some("127.0.0.1".to_owned()),
        mode: ServeMode::Web,
        no_browser: true,
        lan: false,
        static_dir: None,
        cwd: cwd.to_path_buf(),
    })
    .await
    .map_err(Into::into)
}

async fn call_unary(
    ws: &mut WsTestClient,
    id: &str,
    tag: &str,
    payload: Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let frame = ClientRpcFrame::Request {
        id: RpcId::from(id),
        tag: tag.to_owned(),
        payload,
        headers: Vec::new(),
        is_notification: false,
        discard: false,
        trace_id: None,
        span_id: None,
        sampled: None,
    };
    ws.send_text(&encode_client_frame(&frame)?).await?;
    loop {
        for resp in decode_server_frames(&ws.recv_text().await?)? {
            if let ServerRpcFrame::Exit { request_id, exit } = resp
                && request_id == RpcId::from(id)
            {
                return match exit {
                    RpcExit::Success { value } => Ok(value),
                    RpcExit::Failure { cause } => Err(format!("{tag} failed: {cause:?}").into()),
                };
            }
        }
    }
}

async fn next_chunk_for(
    ws: &mut WsTestClient,
    id: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    loop {
        for resp in decode_server_frames(&ws.recv_text().await?)? {
            if let ServerRpcFrame::Chunk { request_id, values } = resp
                && request_id == RpcId::from(id)
                && let Some(first) = values.into_iter().next()
            {
                return Ok(first);
            }
        }
    }
}

async fn pair_client_token(
    server: &RunningServer,
    label: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let now_ms = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let credential = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        issue_pairing_token_with_conn(
            store.connection(),
            &IssuePairingTokenInput {
                scopes: STANDARD_CLIENT_SCOPES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
                ..IssuePairingTokenInput::default()
            },
            now_ms,
        )?
        .credential
    };
    let resp = reqwest::Client::new()
        .post(format!("{}/api/auth/pair", server.origin()))
        .json(&json!({ "token": credential, "clientLabel": label }))
        .send()
        .await?;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await?;
    Ok(body["accessToken"]
        .as_str()
        .ok_or("missing accessToken")?
        .to_owned())
}

#[tokio::test]
async fn host_restart_preserves_approved_spec_and_streams_board_snapshots() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let base_dir = tmp.path().join("host-state");
    let ws_dir = tmp.path().join("host-repo");
    fs::create_dir_all(&ws_dir)?;
    init_git_repo(&ws_dir);

    let (card_id, approved_rev, approved_digest) =
        phase1_create_subscribe_approve(&base_dir, &ws_dir).await?;
    let server2 = spawn_srv(&base_dir, &ws_dir).await?;
    phase2_restart_start_and_check_auth(&server2, &card_id, approved_rev, &approved_digest).await?;
    server2.shutdown().await?;
    Ok(())
}

async fn phase1_create_subscribe_approve(
    base_dir: &Path,
    ws_dir: &Path,
) -> Result<(String, u64, String), Box<dyn std::error::Error>> {
    let server = spawn_srv(base_dir, ws_dir).await?;
    let store = SqliteStore::open(&server.paths().db_path)?;
    ensure_project_store_schema(store.connection())?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(ws_dir.to_string_lossy().as_ref())
            .with_project_id("proj-host-1")
            .with_title("Host Repo"),
    )?;
    let tok1 = pair_client_token(&server, "client-1").await?;
    let mut ws1 = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={tok1}"),
    )
    .await?;

    ws1.send_text(&encode_client_frame(&ClientRpcFrame::Request {
        id: RpcId::from("sub-1"),
        tag: "workflowBoard.subscribe".to_owned(),
        payload: json!({ "projectId": "proj-host-1" }),
        headers: Vec::new(),
        is_notification: false,
        discard: false,
        trace_id: None,
        span_id: None,
        sampled: None,
    })?)
    .await?;
    let init_snap = next_chunk_for(&mut ws1, "sub-1").await?;
    assert_eq!(init_snap["cards"].as_array().map(Vec::len), Some(0));

    let created = call_unary(
        &mut ws1,
        "c-1",
        "workflowBoard.createCard",
        json!({
            "projectId": "proj-host-1",
            "title": "Host Restart Card",
            "brief": "Initial brief",
            "modelSelection": { "instanceId": "devReplay", "model": "dev-replay" },
            "runtimeMode": "full-access",
            "interactionMode": "default"
        }),
    )
    .await?;
    let cid = created["cardId"]
        .as_str()
        .ok_or("missing cardId")?
        .to_owned();
    let after_create_snap = next_chunk_for(&mut ws1, "sub-1").await?;
    assert_eq!(after_create_snap["cards"].as_array().map(Vec::len), Some(1));

    let specified = call_unary(
        &mut ws1,
        "spec-criteria",
        "workflowBoard.updateSpec",
        json!({"cardId":cid,"expectedRevision":created["revision"],"acceptanceCriteria":[{"id":"AC-01","text":"The approved specification remains current after the host restarts."}]}),
    ).await?;
    let approved = call_unary(
        &mut ws1,
        "a-1",
        "workflowBoard.approveSpec",
        json!({ "cardId": cid, "expectedRevision": specified["revision"] }),
    )
    .await?;
    let rev = approved["revision"].as_u64().ok_or("missing revision")?;
    let digest = approved["specApproval"]["specDigest"]
        .as_str()
        .ok_or("missing specDigest")?
        .to_owned();
    server.shutdown().await?;
    Ok((cid, rev, digest))
}

async fn phase2_restart_start_and_check_auth(
    server2: &RunningServer,
    card_id: &str,
    approved_rev: u64,
    approved_digest: &str,
) -> TestResult {
    let tok2 = pair_client_token(server2, "client-2").await?;
    let mut ws2 = WsTestClient::connect(
        server2.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={tok2}"),
    )
    .await?;

    let card2 = call_unary(
        &mut ws2,
        "g-2",
        "workflowBoard.getCard",
        json!({ "cardId": card_id, "projectId": "proj-host-1" }),
    )
    .await?;
    assert_eq!(card2["revision"], json!(approved_rev));
    assert_eq!(card2["specApproval"]["status"], json!("valid"));
    assert_eq!(card2["specApproval"]["specDigest"], json!(approved_digest));

    let _ = call_unary(
        &mut ws2,
        "set-wf",
        "server.updateSettings",
        json!({ "patch": { "workflowsEnabled": true } }),
    )
    .await?;
    let start1 = call_unary(
        &mut ws2,
        "s-1",
        "workflowBoard.startStage",
        json!({
            "cardId": card_id,
            "expectedRevision": approved_rev,
            "stage": "plan"
        }),
    )
    .await?;
    assert_eq!(start1["resumed"], json!(false));
    let tid = start1["threadId"]
        .as_str()
        .ok_or("missing threadId")?
        .to_owned();

    let start2 = call_unary(
        &mut ws2,
        "s-2",
        "workflowBoard.startStage",
        json!({
            "cardId": card_id,
            "expectedRevision": start1["revision"],
            "stage": "plan"
        }),
    )
    .await?;
    assert_eq!(start2["resumed"], json!(true));
    assert_eq!(start2["threadId"], json!(tid));

    let art = call_unary(
        &mut ws2,
        "art-1",
        "workflowBoard.getArtifact",
        json!({ "cardId": card_id, "key": "plan-brief.md" }),
    )
    .await?;
    assert_eq!(art["key"], json!("plan-brief.md"));

    verify_read_only_approve_denied(server2, card_id).await
}

async fn verify_read_only_approve_denied(server2: &RunningServer, card_id: &str) -> TestResult {
    let ro_tok = {
        let store = SqliteStore::open(&server2.paths().db_path)?;
        issue_scoped_session(
            store.connection(),
            IssueSessionInput {
                subject: Some("one-time-token".to_owned()),
                scopes: vec!["orchestration:read".to_owned()],
                ..IssueSessionInput::default()
            },
        )?
        .token
    };
    let mut ws_ro = WsTestClient::connect(
        server2.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={ro_tok}"),
    )
    .await?;
    ws_ro
        .send_text(&encode_client_frame(&ClientRpcFrame::Request {
            id: RpcId::from("ro-1"),
            tag: "workflowBoard.approveSpec".to_owned(),
            payload: json!({ "cardId": card_id, "expectedRevision": 1 }),
            headers: Vec::new(),
            is_notification: false,
            discard: false,
            trace_id: None,
            span_id: None,
            sampled: None,
        })?)
        .await?;
    let mut denied = false;
    while !denied {
        for resp in decode_server_frames(&ws_ro.recv_text().await?)? {
            if let ServerRpcFrame::Exit {
                request_id,
                exit: RpcExit::Failure { cause },
            } = resp
                && request_id == RpcId::from("ro-1")
                && let Some(RpcCauseReason::Fail { error }) = cause.first()
            {
                assert_eq!(error["_tag"], "EnvironmentAuthorizationError");
                assert_eq!(error["requiredScope"], "orchestration:operate");
                denied = true;
            }
        }
    }
    Ok(())
}

#[path = "workflow_board_host/m2_cases.rs"]
mod m2_cases;

async fn start_product_host_fixture(
    root: &Path,
) -> Result<(RunningServer, WsTestClient, WsTestClient), Box<dyn std::error::Error>> {
    let base = root.join("product-state");
    let workspace = root.join("product-repo");
    let restored_workspace = root.join("product-restored");
    fs::create_dir_all(&workspace)?;
    fs::create_dir_all(&restored_workspace)?;
    let server = spawn_srv(&base, &workspace).await?;
    let (client_token, agent_token) = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        ensure_project_store_schema(store.connection())?;
        create_project(
            store.connection(),
            &CreateProjectInput::new(workspace.to_string_lossy().as_ref())
                .with_project_id("proj-product")
                .with_title("Product Repo"),
        )?;
        create_project(
            store.connection(),
            &CreateProjectInput::new(restored_workspace.to_string_lossy().as_ref())
                .with_project_id("proj-restored")
                .with_title("Restored Product"),
        )?;
        let issue = |subject: &str| {
            issue_scoped_session(
                store.connection(),
                IssueSessionInput {
                    subject: Some(subject.to_owned()),
                    scopes: vec![
                        "orchestration:read".to_owned(),
                        "orchestration:operate".to_owned(),
                    ],
                    ..IssueSessionInput::default()
                },
            )
        };
        (
            issue("product-reviewer")?.token,
            issue("thread:product-agent")?.token,
        )
    };
    let client = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={client_token}"),
    )
    .await?;
    let agent = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={agent_token}"),
    )
    .await?;
    Ok((server, client, agent))
}

#[tokio::test]
async fn product_acceptance_uses_authenticated_identity() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (server, mut client, mut agent) = start_product_host_fixture(tmp.path()).await?;

    let command = |id: &str, revision: &Value, action: Value| {
        json!({
            "projectId": "proj-product", "commandId": id, "expectedRevision": revision,
            "expectedBaselineId": null, "action": action,
        })
    };
    let saved = call_unary(
        &mut client,
        "save",
        "workflowBoard.applyProductCommand",
        command("save", &json!(0), json!({
            "type": "saveDraft",
            "target": {
                "title": "Notifications",
                "purpose": "Keep subscribers informed",
                "users": ["Subscribers"],
                "outcomes": ["Receive alerts"],
                "constraints": [],
                "exclusions": [],
                "finishConditions": ["Subscriber can receive an alert"],
                "capabilities": [{"id": "alerts", "title": "Alerts", "outcome": "Subscribers receive an alert"}],
                "journeys": [{
                    "id": "get-alert", "title": "Get an alert", "actor": "Subscriber", "trigger": "New alert",
                    "steps": ["Publish an alert"], "successfulOutcome": "Alert received",
                    "failurePaths": ["Report unavailable destination"], "capabilityIds": ["alerts"],
                }],
                "requirements": [{
                    "id": "receive", "capabilityId": "alerts", "statement": "Deliver an alert",
                    "expectedObservation": "Subscriber receives the published alert",
                }]
            }
        })),
    ).await?;
    let submitted = call_unary(
        &mut client,
        "submit",
        "workflowBoard.applyProductCommand",
        command(
            "submit",
            &saved["revision"],
            json!({
                "type": "submitDraft", "baselineId": saved["draft"]["baselineId"],
            }),
        ),
    )
    .await?;
    let accept = command(
        "accept",
        &submitted["revision"],
        json!({
            "type": "acceptBaseline", "baselineId": submitted["draft"]["baselineId"],
            "digest": submitted["draft"]["digest"],
        }),
    );
    let denied = call_unary(
        &mut agent,
        "deny",
        "workflowBoard.applyProductCommand",
        accept.clone(),
    )
    .await
    .expect_err("agent token must be unable to accept product intent");
    assert!(denied.to_string().contains("client:interactive"));
    let accepted = call_unary(
        &mut client,
        "accept",
        "workflowBoard.applyProductCommand",
        accept,
    )
    .await?;
    assert_eq!(accepted["accepted"]["acceptedBy"], "product-reviewer");
    assert_eq!(
        accepted["coverage"],
        json!([{"capabilityId": "alerts", "cardIds": []}])
    );

    let fetched = call_unary(
        &mut client,
        "read",
        "workflowBoard.getProductTarget",
        json!({"projectId": "proj-product"}),
    )
    .await?;
    assert_eq!(fetched, accepted);
    assert_product_intent_portability(&mut client, &mut agent, &fetched).await?;
    assert_project_decision_queue(&server, &mut client, &mut agent).await?;
    assert_project_design(&mut client, &mut agent, &fetched).await?;
    assert_project_release_identity(&server, &mut client, &fetched).await?;
    server.shutdown().await?;
    Ok(())
}

async fn assert_project_design(
    client: &mut WsTestClient,
    agent: &mut WsTestClient,
    product: &Value,
) -> TestResult {
    let current = call_unary(
        agent,
        "read-design",
        "workflowBoard.getDesign",
        json!({"projectId":"proj-product"}),
    )
    .await?;
    assert_eq!(current["revision"], 0);
    let command = json!({
        "projectId":"proj-product", "commandId":"draft-design", "expectedRevision":0,
        "expectedBaselineId":product["accepted"]["baselineId"],
        "action":{"type":"saveDraft","content":{"title":"Alert design","areas":[],"artifacts":[]}}
    });
    let denied = call_unary(
        agent,
        "deny-design",
        "workflowBoard.applyDesignCommand",
        command.clone(),
    )
    .await
    .expect_err("agent cannot author human design review or acceptance");
    assert!(denied.to_string().contains("client:interactive"));
    let saved = call_unary(
        client,
        "save-design",
        "workflowBoard.applyDesignCommand",
        command,
    )
    .await?;
    assert_eq!(saved["draft"]["createdBy"], "product-reviewer");
    assert_eq!(saved["draft"]["baselineCurrent"], true);
    assert_eq!(saved["draft"]["review"], Value::Null);
    assert!(
        saved["draft"]["structuralIssues"]
            .as_array()
            .is_some_and(|issues| !issues.is_empty())
    );
    Ok(())
}

async fn assert_project_decision_queue(
    server: &RunningServer,
    client: &mut WsTestClient,
    agent: &mut WsTestClient,
) -> TestResult {
    let card = call_unary(client, "decision-card", "workflowBoard.createCard", json!({
        "projectId": "proj-product", "title": "Choose alert delivery", "brief": "Confirm the delivery boundary",
        "modelSelection": {"instanceId": "devReplay", "model": "dev-replay"},
    })).await?;
    call_unary(client, "decision-proposal", "workflowBoard.exploreStep", json!({
        "cardId": card["cardId"], "expectedRevision": card["revision"],
        "answers": [{"decisionId": "DELIVERY", "action": "recommend", "note": "Use the selected subscriber destination"}],
    })).await?;
    let input = json!({"projectId": "proj-product", "status": "unresolved"});
    let page = call_unary(
        agent,
        "decision-list",
        "workflowBoard.listDecisions",
        input.clone(),
    )
    .await?;
    assert_eq!(page["decisions"].as_array().map(Vec::len), Some(1));
    assert_eq!(page["decisions"][0]["cardId"], card["cardId"]);
    assert_eq!(page["decisions"][0]["decision"]["id"], "DELIVERY");
    assert_eq!(page["decisions"][0]["decision"]["dependsOn"], json!([]));
    let other = call_unary(
        client,
        "decision-other-project",
        "workflowBoard.listDecisions",
        json!({"projectId": "proj-restored", "status": "unresolved"}),
    )
    .await?;
    assert_eq!(other["decisions"], json!([]));
    let token = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        issue_scoped_session(
            store.connection(),
            IssueSessionInput {
                subject: Some("queue-no-read".to_owned()),
                scopes: vec!["orchestration:operate".to_owned()],
                ..IssueSessionInput::default()
            },
        )?
        .token
    };
    let mut denied = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={token}"),
    )
    .await?;
    let error = call_unary(
        &mut denied,
        "decision-no-read",
        "workflowBoard.listDecisions",
        input,
    )
    .await
    .expect_err("queue requires read permission");
    assert!(error.to_string().contains("orchestration:read"));
    Ok(())
}

async fn assert_product_intent_portability(
    client: &mut WsTestClient,
    agent: &mut WsTestClient,
    source: &Value,
) -> TestResult {
    let export = "workflowBoard.exportProductIntent";
    let apply = "workflowBoard.applyProductCommand";
    let source_project = json!({"projectId": "proj-product"});
    let destination = json!({"projectId": "proj-restored"});
    let bundle = call_unary(client, "export", export, source_project.clone()).await?;
    assert_eq!(bundle["schemaVersion"], 1);
    assert_eq!(bundle["intent"]["sourceProjectId"], "proj-product");
    assert_eq!(
        bundle["intent"]["acceptedBaselineId"],
        source["accepted"]["baselineId"]
    );
    assert_eq!(
        call_unary(client, "export-empty", export, destination.clone()).await?,
        Value::Null
    );
    let restore = |id: &str, revision: Value, baseline: Value, bundle: &Value| {
        json!({
            "projectId": "proj-restored",
            "commandId": id,
            "expectedRevision": revision,
            "expectedBaselineId": baseline,
            "action": {"type": "restoreIntent", "bundle": bundle},
        })
    };
    let request = restore("restore", json!(0), Value::Null, &bundle);
    let denied = call_unary(agent, "deny-restore", apply, request.clone())
        .await
        .expect_err("agent token must be unable to restore product intent");
    assert!(denied.to_string().contains("client:interactive"));

    let mut tampered = bundle.clone();
    tampered["checksum"] = json!("tampered");
    let rejected = call_unary(
        client,
        "restore-tampered",
        apply,
        restore("restore-tampered", json!(0), Value::Null, &tampered),
    )
    .await
    .expect_err("restore must reject a tampered bundle");
    assert!(rejected.to_string().contains("invalid_input"));

    let restored = call_unary(client, "restore", apply, request.clone()).await?;
    assert_eq!(restored["projectId"], "proj-restored");
    assert_eq!(restored["revision"], 1);
    assert_eq!(restored["accepted"], source["accepted"]);
    assert_eq!(restored["coverage"], source["coverage"]);
    assert_eq!(
        call_unary(client, "restore-replay", apply, request).await?,
        restored
    );
    let occupied = call_unary(
        client,
        "occupied-restore",
        apply,
        restore(
            "occupied-restore",
            restored["revision"].clone(),
            restored["accepted"]["baselineId"].clone(),
            &bundle,
        ),
    )
    .await
    .expect_err("restoring into existing intent must fail");
    assert!(occupied.to_string().contains("invalid_transition"));
    assert_eq!(
        call_unary(
            client,
            "read-restored",
            "workflowBoard.getProductTarget",
            destination
        )
        .await?,
        restored
    );
    Ok(())
}

#[tokio::test]
async fn release_commands_require_human_identity_and_operate_scope() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (server, mut client, mut agent) = start_product_host_fixture(tmp.path()).await?;
    let snapshot = call_unary(
        &mut agent,
        "release-read",
        "workflowBoard.getRelease",
        json!({"projectId":"proj-product"}),
    )
    .await?;
    assert_eq!(snapshot["projectId"], "proj-product");
    let denied = call_unary(
        &mut agent,
        "release-agent-denied",
        "workflowBoard.applyReleaseCommand",
        json!({}),
    )
    .await
    .expect_err("release governance is human only");
    assert!(denied.to_string().contains("client:interactive"));
    let read_only = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        issue_scoped_session(
            store.connection(),
            IssueSessionInput {
                subject: Some("release-observer".to_owned()),
                scopes: vec!["orchestration:read".to_owned()],
                ..IssueSessionInput::default()
            },
        )?
        .token
    };
    let mut observer = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={read_only}"),
    )
    .await?;
    call_unary(
        &mut observer,
        "release-observe",
        "workflowBoard.getRelease",
        json!({"projectId":"proj-product"}),
    )
    .await?;
    let denied = call_unary(
        &mut observer,
        "release-scope-denied",
        "workflowBoard.applyReleaseCommand",
        json!({}),
    )
    .await
    .expect_err("release changes require operate");
    assert!(denied.to_string().contains("orchestration:operate"));
    let invalid = call_unary(
        &mut client,
        "release-validated",
        "workflowBoard.applyReleaseCommand",
        json!({}),
    )
    .await
    .expect_err("interactive request reaches schema validation");
    assert!(!invalid.to_string().contains("client:interactive"));
    let operator = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        issue_scoped_session(
            store.connection(),
            IssueSessionInput {
                subject: Some("release-operator".to_owned()),
                scopes: vec!["orchestration:operate".to_owned()],
                ..IssueSessionInput::default()
            },
        )?
    };
    let mut operator_socket = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", operator.token),
    )
    .await?;
    {
        let store = SqliteStore::open(&server.paths().db_path)?;
        assert!(revoke_session(store.connection(), &operator.session_id)?);
    }
    let revoked = call_unary(
        &mut operator_socket,
        "release-revoked-session",
        "workflowBoard.applyReleaseCommand",
        json!({"projectId":"proj-product","commandId":"after-revoke","expectedRevision":0,"expectedBaselineId":null,
            "action":{"type":"startDelivery","operationId":"operation","operationDigest":"sha256:operation"}}),
    )
    .await
    .expect_err("the existing socket cannot mutate after revocation");
    assert!(
        revoked
            .to_string()
            .contains("release session no longer grants"),
        "{revoked}"
    );
    server.shutdown().await?;
    Ok(())
}

async fn assert_project_release_identity(
    server: &RunningServer,
    client: &mut WsTestClient,
    product: &Value,
) -> TestResult {
    {
        let store = SqliteStore::open(&server.paths().db_path)?;
        let now = "2026-11-28T23:00:00Z";
        store.connection().execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('release-card','proj-product','Accepted change','ship','shipped',?1,?1)", [now])?;
        store.connection().execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('release-receipt','release-card','shipped',1,'snapshot','human',?1,?1,?1)", [now])?;
    }
    let saved = call_unary(client, "release-candidate", "workflowBoard.applyReleaseCommand", json!({
        "projectId":"proj-product", "commandId":"release-candidate", "expectedRevision":0,
        "expectedBaselineId":product["accepted"]["baselineId"],
        "action":{"type":"createCandidate", "content":{
            "title":"Alert release", "acceptedChangeReceiptIds":["release-receipt"], "capabilityIds":["alerts"],
            "artifactIdentity":"manual:alert-package", "sourceIdentity":"commit:alert-source", "destination":"local-validation", "criteria":[{"id":"receive-alert","subjectKind":"requirement","subjectId":"receive","phase":"preDelivery","procedure":"Publish and observe subscriber alert","expectedObservation":"Subscriber receives published alert","accessReady":true}]
        }}
    })).await?;
    assert_eq!(saved["currentCandidate"]["approvedBy"], "product-reviewer");
    assert_eq!(saved["currentCandidate"]["baselineCurrent"], true);
    Ok(())
}
