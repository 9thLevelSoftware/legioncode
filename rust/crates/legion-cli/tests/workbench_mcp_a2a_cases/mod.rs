//! End-to-end `/mcp` (`legion_workbench_*`, `FORBIDDEN_TOP_LEVEL_KEYS`, `AutonomyMode` exposure)
//! and A2A Protocol Adapter (`/.well-known/agent.json`, `/a2a`) integration tests.

use reqwest::Client;
use serde_json::{Value, json};

use super::helpers::{TestResult, connect_ws, issue_token, pair_standard_client, spawn_srv};
use super::{init_git_workspace, rpc_ok};

#[tokio::test]
async fn mcp_workbench_tools_enforce_forbidden_keys_autonomy_modes_and_a2a_lifecycle() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("srv-mcp-a2a")).await?;
    let ws_dir = temp.path().join("repo-mcp-a2a");
    init_git_workspace(&ws_dir)?;

    let client_tok = pair_standard_client(&server).await?;
    let read_only_tok = issue_token(&server, "a2a-reader", &["orchestration:read"])?;
    let mut ws = connect_ws(&server, &client_tok).await?;

    let created = rpc_ok(
        &mut ws,
        "p-create",
        "projects.mutate",
        json!({
            "type": "create",
            "workspaceRoot": ws_dir.to_string_lossy(),
            "title": "MCP A2A Project"
        }),
    )
    .await?;
    let pid = created["id"].as_str().ok_or("pid")?.to_owned();
    let http = Client::new();

    let thread_id = verify_a2a_card_and_task_lifecycle(
        &http,
        server.origin(),
        &client_tok,
        &read_only_tok,
        &pid,
    )
    .await?;

    verify_mcp_workbench_tools_and_autonomy_modes(
        &http,
        server.origin(),
        &client_tok,
        &mut ws,
        &pid,
        &thread_id,
    )
    .await?;

    server.shutdown().await?;
    Ok(())
}

async fn verify_a2a_card_and_task_lifecycle(
    http: &Client,
    origin: &str,
    client_tok: &str,
    read_only_tok: &str,
    pid: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let agent_card: Value = http
        .get(format!("{origin}/.well-known/agent.json"))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(agent_card["capabilities"]["controlContract"], true);
    assert_eq!(agent_card["capabilities"]["sandboxedWorker"], true);

    let unauth = http
        .post(format!("{origin}/a2a"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tasks/send", "params": {} }))
        .send()
        .await?;
    assert_eq!(unauth.status().as_u16(), 401);

    let forbidden = http
        .post(format!("{origin}/a2a"))
        .bearer_auth(read_only_tok)
        .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tasks/send", "params": {} }))
        .send()
        .await?;
    assert_eq!(forbidden.status().as_u16(), 403);

    let submitted: Value = http
        .post(format!("{origin}/a2a"))
        .bearer_auth(client_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tasks/send",
            "params": {
                "id": "a2a-task-1",
                "projectId": pid,
                "message": { "role": "user", "parts": [{ "type": "text", "text": "Inspect repo map" }] }
            }
        }))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(submitted["result"]["id"], "a2a-task-1");
    let thread_id = submitted["result"]["sessionId"]
        .as_str()
        .ok_or("missing mapped thread sessionId")?
        .to_owned();

    let fetched: Value = http
        .post(format!("{origin}/a2a"))
        .bearer_auth(client_tok)
        .json(&json!({ "jsonrpc": "2.0", "id": 4, "method": "tasks/get", "params": { "id": "a2a-task-1" } }))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(fetched["result"]["id"], "a2a-task-1");

    let canceled: Value = http
        .post(format!("{origin}/a2a"))
        .bearer_auth(client_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tasks/cancel",
            "params": { "id": "a2a-task-1", "reason": "Test complete" }
        }))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(canceled["result"]["status"]["state"], "canceled");
    Ok(thread_id)
}

async fn verify_mcp_workbench_tools_and_autonomy_modes(
    http: &Client,
    origin: &str,
    client_tok: &str,
    ws: &mut super::helpers::ws_client::WsTestClient,
    pid: &str,
    thread_id: &str,
) -> TestResult {
    let call_mcp = |tool: &str, args: Value| {
        let http = http.clone();
        let origin_s = origin.to_owned();
        let tok = client_tok.to_owned();
        let tid = thread_id.to_owned();
        let tool_s = tool.to_owned();
        async move {
            http.post(format!("{origin_s}/mcp"))
                .header("accept", "application/json, text/event-stream")
                .header("content-type", "application/json")
                .header("x-legioncode-thread-id", tid)
                .bearer_auth(tok)
                .json(&json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "method": "tools/call",
                    "params": { "name": tool_s, "arguments": args }
                }))
                .send()
                .await?
                .json::<Value>()
                .await
        }
    };

    let ctx_res = call_mcp(
        "legion_workbench_read_context_pack",
        json!({ "projectId": pid }),
    )
    .await?;
    assert_eq!(ctx_res["result"]["isError"], false);

    for bad_key in ["approve", "apply", "status", "updateHarnessPolicy"] {
        let mut bad_args = json!({
            "projectId": pid,
            "title": "Bypass attempt",
            "summary": "Attempt auto-apply",
            "targetKind": "agents_md",
            "targetPath": "AGENTS.md",
            "proposedDiff": "+bad"
        });
        bad_args[bad_key] = json!(true);
        let bypass = call_mcp("legion_workbench_propose_lesson", bad_args).await?;
        assert_eq!(bypass["result"]["isError"], true, "must block {bad_key}");
    }

    let sensor_res = call_mcp(
        "legion_workbench_report_sensor",
        json!({ "projectId": pid, "sensorId": "custom-lint", "label": "Custom Lint", "kind": "computational", "sensorStatus": "passed" }),
    )
    .await?;
    assert_eq!(sensor_res["result"]["isError"], false);

    let _ = rpc_ok(
        ws,
        "m-assist",
        "workbench.setAutonomyMode",
        json!({ "projectId": pid, "autonomyMode": "assist" }),
    )
    .await?;
    let assist_ro = call_mcp(
        "legion_workbench_read_context_pack",
        json!({ "projectId": pid }),
    )
    .await?;
    assert_eq!(assist_ro["result"]["isError"], false);
    let assist_mut = call_mcp(
        "legion_workbench_propose_lesson",
        json!({ "projectId": pid, "title": "Blocked", "summary": "Read-only", "targetKind": "agents_md", "targetPath": "AGENTS.md", "proposedDiff": "+rule" }),
    )
    .await?;
    assert_eq!(assist_mut["result"]["isError"], true);

    let _ = rpc_ok(
        ws,
        "m-manual",
        "workbench.setAutonomyMode",
        json!({ "projectId": pid, "autonomyMode": "manual" }),
    )
    .await?;
    let manual_list: Value = http
        .post(format!("{origin}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .header("x-legioncode-thread-id", thread_id)
        .bearer_auth(client_tok)
        .json(&json!({ "jsonrpc": "2.0", "id": 99, "method": "tools/list", "params": {} }))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(manual_list["result"]["tools"], json!([]));

    let manual_a2a: Value = http
        .post(format!("{origin}/a2a"))
        .bearer_auth(client_tok)
        .json(&json!({ "jsonrpc": "2.0", "id": 100, "method": "tasks/send", "params": { "projectId": pid, "prompt": "Refuse" } }))
        .send()
        .await?
        .json()
        .await?;
    assert!(manual_a2a.get("error").is_some());
    Ok(())
}
