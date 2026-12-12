//! Committed task and access mutations update existing client subscriptions.

use super::helpers as support;

use legion_protocol::rpc_codec::{
    ClientRpcFrame, RpcExit, RpcId, ServerRpcFrame, decode_server_frames, encode_client_frame,
};
use serde_json::{Value, json};
use support::ws_client::WsTestClient;
use support::{call_unary, connect_ws, issue_token, spawn_srv};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

async fn subscribe(client: &mut WsTestClient, id: &str, tag: &str) -> Result<Value> {
    client
        .send_text(&encode_client_frame(&ClientRpcFrame::Request {
            id: RpcId::from(id),
            tag: tag.into(),
            payload: json!({}),
            headers: Vec::new(),
            is_notification: false,
            discard: false,
            trace_id: None,
            span_id: None,
            sampled: None,
        })?)
        .await?;
    chunk(client, id).await
}

async fn chunk(client: &mut WsTestClient, id: &str) -> Result<Value> {
    loop {
        for frame in decode_server_frames(&client.recv_text().await?)? {
            match frame {
                ServerRpcFrame::Chunk { request_id, values } if request_id == RpcId::from(id) => {
                    return values
                        .into_iter()
                        .next()
                        .ok_or_else(|| "Empty snapshot".into());
                }
                ServerRpcFrame::Exit { request_id, exit } if request_id == RpcId::from(id) => {
                    return Err(format!("Subscription ended: {exit:?}").into());
                }
                _ => {}
            }
        }
    }
}

fn success(exit: RpcExit) -> Result<Value> {
    match exit {
        RpcExit::Success { value } => Ok(value),
        other => Err(format!("RPC failure: {other:?}").into()),
    }
}

#[tokio::test]
async fn task_and_pairing_mutations_refresh_two_live_clients() -> Result {
    let temporary = tempfile::tempdir()?;
    let server = spawn_srv(temporary.path()).await?;
    let token = issue_token(&server, "stream-test", &["*"])?;
    let mut tasks = connect_ws(&server, &token).await?;
    let mut access = connect_ws(&server, &token).await?;
    let mut actor = connect_ws(&server, &token).await?;
    assert!(
        subscribe(&mut tasks, "tasks", "scheduledTasks.subscribe").await?["tasks"]
            .as_array()
            .ok_or("tasks")?
            .is_empty()
    );
    let initial = subscribe(&mut access, "access", "subscribeAuthAccess").await?;
    assert!(
        initial["payload"]["pairingLinks"]
            .as_array()
            .ok_or("links")?
            .is_empty()
    );
    success(call_unary(&mut actor,"create-task","scheduledTasks.upsert",json!({"taskId":"stream-task","title":"Visible task","prompt":"Inspect","projectId":"fixture","schedule":{"type":"interval","everyMs":3_600_000},"modelSelection":{"instanceId":"devReplay","model":"showcase"}})).await?)?;
    let created = chunk(&mut tasks, "tasks").await?;
    assert_eq!(created["tasks"][0]["id"], "stream-task");
    assert!(!created["timeZone"].as_str().ok_or("timezone")?.is_empty());
    success(
        call_unary(
            &mut actor,
            "disable-task",
            "scheduledTasks.setEnabled",
            json!({"taskId":"stream-task","enabled":false}),
        )
        .await?,
    )?;
    assert_eq!(
        chunk(&mut tasks, "tasks").await?["tasks"][0]["enabled"],
        false
    );
    success(
        call_unary(
            &mut actor,
            "delete-task",
            "scheduledTasks.delete",
            json!({"taskId":"stream-task"}),
        )
        .await?,
    )?;
    assert!(
        chunk(&mut tasks, "tasks").await?["tasks"]
            .as_array()
            .ok_or("tasks")?
            .is_empty()
    );
    let http = reqwest::Client::builder().no_proxy().build()?;
    let response = http
        .post(format!("{}/api/auth/pairing-token", server.origin()))
        .bearer_auth(&token)
        .json(&json!({"scopes":["orchestration:read"],"label":"Test reader"}))
        .send()
        .await?;
    assert_eq!(response.status(), 200);
    let link: Value = response.json().await?;
    let changed = chunk(&mut access, "access").await?;
    assert_eq!(changed["payload"]["pairingLinks"][0]["id"], link["id"]);
    assert!(changed["revision"].as_u64() > initial["revision"].as_u64());
    let response = http
        .post(format!("{}/api/auth/pairing-links/revoke", server.origin()))
        .bearer_auth(&token)
        .json(&json!({"id":link["id"]}))
        .send()
        .await?;
    assert_eq!(response.status(), 200);
    assert!(
        chunk(&mut access, "access").await?["payload"]["pairingLinks"]
            .as_array()
            .ok_or("links")?
            .is_empty()
    );
    drop((tasks, access, actor));
    server.shutdown().await?;
    Ok(())
}
