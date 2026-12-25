//! Architecture RPC scopes, path checks and MCP parity through `serve::rpc::dispatch`.

use std::fs;

use serde_json::json;

use super::dispatch;
use super::tests_core::{assert_err_tag, assert_ok, build_test_state};

#[tokio::test]
async fn architecture_rpc_and_mcp_use_the_project_service() {
    use legion_contracts::permissions::{
        EnvironmentScope, WsMethod, server_required_scopes_for_rpc,
    };
    use legion_persistence::project_store::{CreateProjectInput, create_project};

    let (temporary, state) = build_test_state();
    let workspace = temporary.path().join("workspace");
    fs::create_dir_all(workspace.join("src")).expect("workspace");
    fs::write(
        workspace.join("src/lib.rs"),
        "pub fn answer() -> u32 { 42 }\n",
    )
    .expect("source");
    let project = {
        let db = state.orchestrator.sink().db().lock().expect("db");
        create_project(&*db, &CreateProjectInput::new(workspace.to_string_lossy()))
            .expect("project")
    };
    for method in [
        "architecture.snapshot",
        "architecture.refresh",
        "architecture.impact",
        "architecture.source",
        "architecture.imports",
    ] {
        let parsed = WsMethod::parse(method).expect("method");
        assert_eq!(
            server_required_scopes_for_rpc(&parsed, None).expect("scope"),
            vec![EnvironmentScope::FilesystemRead]
        );
    }
    let snapshot = assert_ok(
        dispatch(
            &state,
            "architecture.snapshot",
            json!({ "projectId": project.id }),
        )
        .await,
        "architecture snapshot",
    );
    assert!(
        snapshot["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .any(|node| node["id"] == "component:src")
    );
    assert_err_tag(
        dispatch(
            &state,
            "architecture.snapshot",
            json!({ "projectId": project.id, "scope": "../outside" }),
        )
        .await,
        "ArchitectureRequestError",
        "unsafe scope",
    );
    let caller = crate::serve::mcp_milestones::McpCallerContext {
        draft_authority: None,
        chat_authority: None,
        session_id: None,
        subject: None,
        thread_id: None,
        has_thread_scope: false,
        managed_stage_run_id: None,
    };
    let result = crate::serve::mcp_tools::call_tool(
        &state,
        &caller,
        "legion_architecture_read",
        &json!({"projectId":project.id,"action":"snapshot"}),
    )
    .await;
    assert_eq!(result["isError"], false);
    assert_eq!(
        result["structuredContent"]["sourceRevision"],
        snapshot["sourceRevision"]
    );
}
