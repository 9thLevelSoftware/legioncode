use super::helpers::{TestResult, call_unary, connect_ws, issue_token, spawn_srv};
use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use serde_json::{Value, json};

fn requests() -> [(&'static str, Value); 2] {
    [
        (
            "workflowBoard.advanceIntegrationRef",
            json!({
                "projectId":"no-release", "commandId":"never-claimed", "subject":{
                    "authority":{"releaseRevision":0,"candidateId":"unknown-candidate","candidateDigest":"candidate","baselineId":"baseline","baselineDigest":"baseline-digest","evidenceDigest":"evidence"},
                    "repositoryDigest":"repository","checkoutDigest":"checkout","sourceDigest":"source","gitRunnerDigest":"runner",
                    "targetRef":"refs/legioncode/integration/untrusted", "expectedOldCommit":null,"desiredCommit":"0000000000000000000000000000000000000001"
                }
            }),
        ),
        (
            "workflowBoard.reconcileIntegrationRef",
            json!({"projectId":"no-release","claimId":"unknown-claim","expectedReceiptDigest":"stale-receipt"}),
        ),
    ]
}
fn failure(exit: RpcExit) -> Value {
    let RpcExit::Failure { cause } = exit else {
        panic!("unexpected authority acceptance")
    };
    let Some(RpcCauseReason::Fail { error }) = cause.first() else {
        panic!("expected typed failure: {cause:?}")
    };
    error.clone()
}
async fn reject_callers(server: &legion_cli::serve::RunningServer) -> TestResult {
    let mcp = issue_token(server, "mcp-client:wildcard", &["*"])?;
    let Err(error) = connect_ws(server, &mcp).await else {
        panic!("MCP client token must not open a human WebSocket");
    };
    assert!(error.to_string().contains("HTTP/1.1 401"));
    for (subject, scopes, missing) in [
        (
            "human-operate",
            vec!["orchestration:operate"],
            Some("source-control:write"),
        ),
        (
            "human-source",
            vec!["source-control:write"],
            Some("orchestration:operate"),
        ),
        ("thread:wildcard", vec!["*"], None),
        ("mcp-oauth:wildcard", vec!["*"], None),
        ("peer-link:wildcard", vec!["*"], None),
    ] {
        let token = issue_token(server, subject, &scopes)?;
        let mut ws = connect_ws(server, &token).await?;
        for (method, payload) in requests() {
            let error = failure(call_unary(&mut ws, "ref-denied", method, payload).await?);
            if let Some(scope) = missing {
                assert_eq!(
                    error["_tag"], "EnvironmentAuthorizationError",
                    "{subject} {method}: {error}"
                );
                assert_eq!(
                    error["requiredScope"], "orchestration:operate",
                    "{subject} {method}: {error}"
                );
                assert_eq!(
                    error["requiredPermission"], scope,
                    "{subject} {method}: {error}"
                );
            } else {
                assert!(
                    error["_tag"] == "EnvironmentAuthorizationError"
                        || (error["_tag"] == "ProductTargetRequestError"
                            && error["message"]
                                .as_str()
                                .is_some_and(|message| message.contains("current human session"))),
                    "{subject} {method} must fail human authority: {error}"
                );
            }
        }
    }
    Ok(())
}
#[tokio::test]
async fn ws_integration_ref_recovery_and_writes_require_exact_authority() -> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("integration-ref-scope")).await?;
    let read = issue_token(&server, "human-read", &["orchestration:read"])?;
    let mut reader = connect_ws(&server, &read).await?;
    let RpcExit::Success { value } = call_unary(
        &mut reader,
        "ref-journal",
        "workflowBoard.integrationRefRecovery",
        json!({"projectId":"no-release"}),
    )
    .await?
    else {
        panic!("read scope must inspect journal without a release")
    };
    assert_eq!(value["unresolved"], json!([]));
    assert_eq!(value["truncated"], false);
    assert_eq!(value["recentlyReconciled"], json!([]));
    assert!(value.get("integrationRefHistory").is_none());
    reject_callers(&server).await?;
    let human = issue_token(
        &server,
        "ref-owner",
        &["orchestration:operate", "source-control:write"],
    )?;
    let mut writer = connect_ws(&server, &human).await?;
    for (method, payload) in requests() {
        let error = failure(call_unary(&mut writer, "ref-domain", method, payload).await?);
        assert_eq!(
            error["_tag"], "ProductTargetRequestError",
            "authorized human must reach service: {method}: {error}"
        );
        assert_eq!(error["code"], "invalid_transition");
        if method == "workflowBoard.reconcileIntegrationRef" {
            assert!(error["message"].as_str().is_some_and(|message| {
                message.contains("Integration claim is unavailable for this project")
            }));
        }
    }
    let store = legion_persistence::sqlite::SqliteStore::open(&server.paths().db_path)?;
    let count: i64 = store.connection().query_row(
        "SELECT COUNT(*) FROM product_integration_ref_journal",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0, "no refused/stale request may create a claim");
    drop(store);
    server.shutdown().await?;
    Ok(())
}
