use super::helpers::{TestResult, call_unary, connect_ws, issue_token, spawn_srv};
use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use serde_json::{Value, json};

fn failure(exit: RpcExit) -> Value {
    let RpcExit::Failure { cause } = exit else {
        panic!("unexpected set acceptance")
    };
    let Some(RpcCauseReason::Fail { error }) = cause.first() else {
        panic!("expected typed failure: {cause:?}")
    };
    error.clone()
}
fn request(method: &str) -> Value {
    let mut payload = json!({"projectId":"missing-project","cardId":"missing-card"});
    if method != "workflowBoard.getCliComponentAssuranceSet" {
        payload["source"] = json!([]);
    }
    if method == "workflowBoard.bindCliComponentAssuranceSet" {
        payload["commandId"] = json!("never-bound");
        payload["expectedRevision"] = json!(1);
        payload["expectedSetDigest"] = Value::Null;
        payload["expectedBindingDigest"] = Value::Null;
        payload["subjects"] = json!([]);
    }
    payload
}
#[tokio::test]
async fn ws_component_assurance_set_scopes_and_invalid_inputs_never_claim() -> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("component-set-scope")).await?;
    let methods = [
        "workflowBoard.getCliComponentAssuranceSet",
        "workflowBoard.previewCliComponentAssuranceSet",
        "workflowBoard.bindCliComponentAssuranceSet",
    ];
    for (subject, scopes) in [
        ("human-none", vec!["source-control:read"]),
        ("human-read", vec!["orchestration:read"]),
        (
            "human-operate",
            vec!["orchestration:read", "orchestration:operate"],
        ),
    ] {
        let token = issue_token(&server, subject, &scopes)?;
        let mut ws = connect_ws(&server, &token).await?;
        for method in methods {
            let error = failure(call_unary(&mut ws, "set-scope", method, request(method)).await?);
            let allowed =
                subject == "human-operate" || (subject == "human-read" && method != methods[2]);
            if allowed {
                assert_eq!(
                    error["_tag"], "WorkflowBoardRequestError",
                    "{subject} {method}: {error}"
                );
                assert!(
                    error["code"] == "project_not_found"
                        || error["code"] == "card_not_found"
                        || error["code"] == "invalid_input",
                    "{method}: {error}"
                );
            } else {
                assert_eq!(
                    error["_tag"], "EnvironmentAuthorizationError",
                    "{subject} {method}: {error}"
                );
            }
        }
    }
    for subject in [
        "thread:set-agent",
        "mcp-oauth:set-agent",
        "peer-link:set-agent",
    ] {
        let token = issue_token(&server, subject, &["*"])?;
        let mut ws = connect_ws(&server, &token).await?;
        let method = methods[2];
        let error = failure(call_unary(&mut ws, "set-agent", method, request(method)).await?);
        assert_eq!(
            error["_tag"], "EnvironmentAuthorizationError",
            "{subject}: {error}"
        );
    }
    let store = legion_persistence::sqlite::SqliteStore::open(&server.paths().db_path)?;
    for table in [
        "workflow_board_component_assurance_sets",
        "workflow_board_component_assurance_set_heads",
        "workflow_board_component_assurance_bindings",
        "workflow_board_component_assurance_claims",
    ] {
        let count: i64 =
            store
                .connection()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
        assert_eq!(count, 0, "refused set dispatch created {table}");
    }
    drop(store);
    server.shutdown().await?;
    Ok(())
}
