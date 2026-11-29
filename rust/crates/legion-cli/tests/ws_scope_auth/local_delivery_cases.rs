use super::helpers::{TestResult, call_unary, connect_ws, issue_token, spawn_srv};
use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use serde_json::{Value, json};
fn failure(exit: RpcExit) -> Value {
    let RpcExit::Failure { cause } = exit else {
        panic!("unexpected local target effect")
    };
    let Some(RpcCauseReason::Fail { error }) = cause.first() else {
        panic!("missing typed failure")
    };
    error.clone()
}
#[tokio::test]
async fn local_delivery_routes_require_human_operate_and_operator_configuration() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let server = spawn_srv(&tmp.path().join("local-target-scope")).await?;
    let methods = [
        "workflowBoard.runLocalDelivery",
        "workflowBoard.reconcileLocalDelivery",
    ];
    for (subject, scopes, allowed) in [
        ("local-target-read", vec!["orchestration:read"], false),
        ("local-target-human", vec!["orchestration:operate"], true),
        ("thread:local-target", vec!["*"], false),
    ] {
        let token = issue_token(&server, subject, &scopes)?;
        let mut ws = connect_ws(&server, &token).await?;
        let descriptor = failure_or_null(
            call_unary(
                &mut ws,
                "local-target-descriptor",
                "workflowBoard.getLocalDeliveryTarget",
                json!({"projectId":"missing-project"}),
            )
            .await?,
        );
        if subject == "local-target-read" || subject == "thread:local-target" {
            assert_eq!(descriptor, Value::Null);
        }
        for method in methods {
            let error=failure(call_unary(&mut ws,"local-target",method,json!({"projectId":"missing-project","operationId":"missing-operation","operationDigest":"sha256:missing"})).await?);
            assert_eq!(
                error["_tag"],
                if allowed {
                    "ProductTargetRequestError"
                } else {
                    "EnvironmentAuthorizationError"
                },
                "{subject} {method}: {error}"
            );
        }
    }
    let store = legion_persistence::sqlite::SqliteStore::open(&server.paths().db_path)?;
    let count: i64 = store.connection().query_row(
        "SELECT COUNT(*) FROM product_release_delivery_operations",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn failure_or_null(exit: RpcExit) -> Value {
    match exit {
        RpcExit::Success { value } => value,
        other @ RpcExit::Failure { .. } => failure(other),
    }
}
