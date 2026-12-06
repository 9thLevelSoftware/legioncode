//! End-to-end integration tests for `legion-cli` Wave 2 Harness & Loop Workbench surfaces:
//! 1. All 12 `workbench.*` WS RPCs + `capabilities.harnessWorkbench == true` + human-only client guards
//! 2. Scoped `/mcp` `legion_workbench_*` tools, `FORBIDDEN_TOP_LEVEL_KEYS`, and `AutonomyMode` filtering
//! 3. Isolated A2A Protocol Adapter (`GET /.well-known/agent.json` & authenticated `POST /a2a`)

#[path = "support/ws_auth_helpers.rs"]
pub(crate) mod helpers;
#[path = "workbench_mcp_a2a_cases/mod.rs"]
mod mcp_a2a_cases;

use std::fs;
use std::path::Path;
use std::process::Command as StdCommand;

use helpers::{
    TestResult, assert_auth_denied, call_unary, connect_ws, issue_token, pair_standard_client,
    spawn_srv,
};
use legion_protocol::rpc_codec::RpcExit;
use serde_json::{Value, json};

pub(crate) fn init_git_workspace(dir: &std::path::Path) -> TestResult {
    fs::create_dir_all(dir)?;
    for args in [
        &["init"][..],
        &["config", "user.email", "wb@legion.local"][..],
        &["config", "user.name", "WB Test"][..],
    ] {
        let st = StdCommand::new("git")
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(args)
            .status()?;
        assert!(st.success(), "git {args:?} failed");
    }
    fs::write(
        dir.join("AGENTS.md"),
        "# Workspace Repo Map\nConcise rules.\n",
    )?;
    let add = StdCommand::new("git")
        .current_dir(dir)
        .args(["add", "."])
        .status()?;
    assert!(add.success());
    let commit = StdCommand::new("git")
        .current_dir(dir)
        .args(["commit", "-m", "init"])
        .status()?;
    assert!(commit.success());
    Ok(())
}

pub(crate) async fn rpc_ok(
    ws: &mut helpers::ws_client::WsTestClient,
    id: &str,
    method: &str,
    payload: Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    match call_unary(ws, id, method, payload).await? {
        RpcExit::Success { value } => Ok(value),
        other @ RpcExit::Failure { .. } => Err(format!("{method} failed: {other:?}").into()),
    }
}

#[tokio::test]
async fn ws_workbench_rpcs_enforce_human_guards_and_complete_full_lifecycle() -> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("srv-wb")).await?;
    let ws_dir = temp.path().join("repo-wb");
    init_git_workspace(&ws_dir)?;

    let client_tok = pair_standard_client(&server).await?;
    let thread_tok = issue_token(
        &server,
        "thread:thr-agent-wb",
        &["orchestration:read", "orchestration:operate"],
    )?;

    let mut ws_client = connect_ws(&server, &client_tok).await?;
    let mut ws_agent = connect_ws(&server, &thread_tok).await?;

    let cfg = rpc_ok(&mut ws_client, "cfg-1", "server.getConfig", json!({})).await?;
    assert_eq!(cfg["environment"]["capabilities"]["harnessWorkbench"], true);

    let created = rpc_ok(
        &mut ws_client,
        "proj-1",
        "projects.mutate",
        json!({
            "type": "create",
            "workspaceRoot": ws_dir.to_string_lossy(),
            "title": "WB Project"
        }),
    )
    .await?;
    let pid = created["id"]
        .as_str()
        .ok_or("missing project id")?
        .to_owned();

    verify_agent_guards_and_health(&mut ws_client, &mut ws_agent, &pid).await?;
    verify_codify_archive_and_hermes(&mut ws_client, &mut ws_agent, &pid, &ws_dir).await?;

    server.shutdown().await?;
    Ok(())
}

async fn verify_agent_guards_and_health(
    ws_client: &mut helpers::ws_client::WsTestClient,
    ws_agent: &mut helpers::ws_client::WsTestClient,
    pid: &str,
) -> TestResult {
    for (req_id, method, body) in [
        (
            "ag-1",
            "workbench.setAutonomyMode",
            json!({ "projectId": pid, "autonomyMode": "automate" }),
        ),
        (
            "ag-2",
            "workbench.updateHarnessPolicy",
            json!({ "projectId": pid, "overrides": [] }),
        ),
        (
            "ag-3",
            "workbench.resolveLesson",
            json!({ "projectId": pid, "lessonId": "l-1", "action": "approve" }),
        ),
    ] {
        assert_auth_denied(
            call_unary(ws_agent, req_id, method, body).await?,
            "orchestration:operate",
            "client:interactive",
        );
    }

    let pack1 = rpc_ok(
        ws_client,
        "wb-1",
        "workbench.getContextPack",
        json!({ "projectId": pid }),
    )
    .await?;
    assert_eq!(pack1["repoMapPath"], "AGENTS.md");

    let pack2 = rpc_ok(
        ws_client,
        "wb-2",
        "workbench.refreshContextPack",
        json!({ "projectId": pid, "repoMapBudgetLines": 150 }),
    )
    .await?;
    assert_eq!(pack2["repoMapWithinBudget"], true);

    let mode_res = rpc_ok(
        ws_client,
        "wb-3",
        "workbench.setAutonomyMode",
        json!({ "projectId": pid, "autonomyMode": "delegate" }),
    )
    .await?;
    assert_eq!(mode_res["autonomyMode"], "delegate");

    let pol_res = rpc_ok(
        ws_client,
        "wb-4",
        "workbench.updateHarnessPolicy",
        json!({
            "projectId": pid,
            "overrides": [{ "ruleId": "no-rm-rf", "verdict": "deny", "pattern": "rm -rf /", "reason": "Safety" }]
        }),
    )
    .await?;
    assert_eq!(pol_res["overrides"].as_array().map(Vec::len), Some(1));

    let qual = rpc_ok(
        ws_client,
        "wb-5",
        "workbench.qualifyRuntime",
        json!({ "projectId": pid, "providerInstanceId": "devReplay", "sandboxBackend": "copy" }),
    )
    .await?;
    assert_eq!(qual["status"], "qualified");

    let health = rpc_ok(
        ws_client,
        "wb-6",
        "workbench.getHarnessHealth",
        json!({ "projectId": pid }),
    )
    .await?;
    assert_eq!(health["autonomyMode"], "delegate");
    assert_eq!(health["harnessPresent"], true);
    Ok(())
}

async fn verify_codify_archive_and_hermes(
    ws_client: &mut helpers::ws_client::WsTestClient,
    ws_agent: &mut helpers::ws_client::WsTestClient,
    pid: &str,
    ws_dir: &Path,
) -> TestResult {
    let lesson = rpc_ok(
        ws_agent,
        "wb-7",
        "workbench.proposeLesson",
        json!({
            "projectId": pid,
            "lessonId": "lesson-rpc-1",
            "title": "Keep modules small",
            "summary": "Split files under 400 LOC",
            "targetKind": "agents_md",
            "targetPath": "AGENTS.md",
            "proposedDiff": "--- a/AGENTS.md\n+++ b/AGENTS.md\n@@ -1,1 +1,2 @@\n+- Keep Rust modules <= 400 LOC.\n"
        }),
    )
    .await?;
    assert_eq!(lesson["status"], "proposed");

    let listed = rpc_ok(
        ws_client,
        "wb-8",
        "workbench.listLessons",
        json!({ "projectId": pid }),
    )
    .await?;
    assert_eq!(listed["lessons"].as_array().map(Vec::len), Some(1));

    let approved = rpc_ok(
        ws_client,
        "wb-9a",
        "workbench.resolveLesson",
        json!({ "projectId": pid, "lessonId": "lesson-rpc-1", "action": "approve" }),
    )
    .await?;
    assert_eq!(approved["lesson"]["status"], "approved");

    let applied = rpc_ok(
        ws_client,
        "wb-9b",
        "workbench.resolveLesson",
        json!({ "projectId": pid, "lessonId": "lesson-rpc-1", "action": "apply" }),
    )
    .await?;
    assert_eq!(applied["lesson"]["status"], "applied");
    assert!(fs::read_to_string(ws_dir.join("AGENTS.md"))?.contains("<= 400 LOC"));

    let card = rpc_ok(
        ws_client,
        "card-1",
        "workflowBoard.createCard",
        json!({ "projectId": pid, "title": "Archive Target", "brief": "Archive me" }),
    )
    .await?;
    let cid = card["cardId"].as_str().ok_or("cardId")?;

    let archived = rpc_ok(
        ws_client,
        "wb-10",
        "workbench.archiveRun",
        json!({ "projectId": pid, "cardId": cid }),
    )
    .await?;
    assert!(
        archived["manifestDigest"]
            .as_str()
            .is_some_and(|s| s.starts_with("sha256:"))
    );

    let listed_arch = rpc_ok(
        ws_client,
        "wb-11",
        "workbench.listArchives",
        json!({ "projectId": pid, "cardId": cid }),
    )
    .await?;
    assert_eq!(listed_arch["archives"].as_array().map(Vec::len), Some(1));

    let yaml_src = "id: triage_loop\nname: workbench.triageLoop\nversion: 1\ntriggers:\n  - manual\nnodes:\n  plan_step:\n    kind: agent_task\n    goal_mode: true\n    goal_max_turns: 3\n    prompt: Plan fix\n";
    let imported = rpc_ok(
        ws_client,
        "wb-12",
        "workbench.importHermesYaml",
        json!({ "projectId": pid, "fileName": ".legion/workflows/triage_loop.yaml", "yamlSource": yaml_src, "dryRun": true }),
    )
    .await?;
    assert_eq!(imported["saved"], false);
    assert_eq!(imported["nodes"].as_array().map(Vec::len), Some(1));
    Ok(())
}
