use super::{TestResult, WsTestClient, call_unary, start_product_host_fixture};
use legion_cli::serve::RunningServer;
use legion_persistence::{
    auth_mutations::revoke_session,
    pairing_tokens::{
        IssuePairingTokenInput, STANDARD_CLIENT_SCOPES, issue_pairing_token_with_conn,
    },
    sqlite::SqliteStore,
};
use serde_json::{Value, json};

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Checks transport authority for each command against one paired fixture"
)]
async fn paired_component_assurance_transport_requires_current_human_operate_authority()
-> TestResult {
    let temp = tempfile::tempdir()?;
    let (server, mut creator, mut agent) = start_product_host_fixture(temp.path()).await?;
    let created = call_unary(
        &mut creator,
        "assurance-create",
        "workflowBoard.createCard",
        json!({
        "projectId":"proj-product","title":"Assurance permissions","brief":"Inspect bounded JSON",
        "sourceType":"idea","assistanceMode":"guided"}),
    )
    .await?;
    let card = created["cardId"].as_str().ok_or("card")?;
    let scope = json!({"projectId":"proj-product","cardId":card,"source":{
        "planKey":"plan","methodKey":"method","criterionId":"AC-01","methodId":"price-method",
        "validatorId":"native-price","assetEntryId":"local-json"}});
    let (mut operator, session) = pair(&server, STANDARD_CLIENT_SCOPES).await?;
    let (mut reader, _) = pair(&server, &["orchestration:read"]).await?;
    for (client, label) in [(&mut operator, "paired"), (&mut reader, "reader")] {
        let error = call_unary(
            client,
            &format!("preview-{label}"),
            "workflowBoard.previewCliComponentAssurance",
            scope.clone(),
        )
        .await
        .expect_err("unconfigured assets cannot produce an assurance preview");
        assert!(
            error
                .to_string()
                .contains("No CLI assurance adoption draft"),
            "{error}"
        );
    }
    let commands = commands(&scope, &created["revision"]);
    for (index, (method, payload)) in commands.iter().enumerate() {
        let denied = call_unary(
            &mut agent,
            &format!("agent-{index}"),
            method,
            payload.clone(),
        )
        .await
        .expect_err("agent cannot bind or execute human-owned assurance");
        assert!(
            denied.to_string().contains("client:interactive"),
            "{denied}"
        );
        let denied = call_unary(
            &mut reader,
            &format!("reader-{index}"),
            method,
            payload.clone(),
        )
        .await
        .expect_err("read-only paired client cannot mutate assurance");
        assert!(
            denied.to_string().contains("orchestration:operate"),
            "{denied}"
        );
        let unavailable = call_unary(
            &mut operator,
            &format!("operator-{index}"),
            method,
            payload.clone(),
        )
        .await
        .expect_err("authenticated operator still requires source binding and approved assets");
        let message = unavailable.to_string();
        assert!(
            !message.contains("Unsupported") && !message.contains("Unknown method"),
            "{message}"
        );
        assert!(
            message.contains("No CLI assurance adoption draft")
                || message.contains("trusted component asset")
                || message.contains("approved Execute or Ship"),
            "{message}"
        );
    }
    let store = SqliteStore::open(&server.paths().db_path)?;
    assert!(revoke_session(store.connection(), &session)?);
    for (index, (method, payload)) in commands.iter().enumerate() {
        let denied = call_unary(
            &mut operator,
            &format!("revoked-{index}"),
            method,
            payload.clone(),
        )
        .await
        .expect_err("revocation must stop an already connected operator");
        let message = denied.to_string();
        assert!(
            message.contains("orchestration:operate")
                || message.contains("current authenticated human operate grant"),
            "{message}"
        );
    }
    let count:i64=store.connection().query_row("SELECT (SELECT count(*) FROM workflow_board_component_assurance_bindings)+(SELECT count(*) FROM workflow_board_component_assurance_claims)",[],|row|row.get(0))?;
    assert_eq!(count, 0);
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn commands(scope: &Value, revision: &Value) -> Vec<(&'static str, Value)> {
    let mut run = scope.clone();
    run["commandId"] = json!("transport-run");
    run["expectedRevision"] = revision.clone();
    run["expectedBindingDigest"] = json!(format!("sha256:{}", "a".repeat(64)));
    let mut bind = scope.clone();
    bind["commandId"] = json!("transport-bind");
    bind["expectedRevision"] = revision.clone();
    bind["expectedBindingDigest"] = Value::Null;
    let digest = format!("sha256:{}", "a".repeat(64));
    bind["subject"] = json!({"sourceDigest":digest,"assuranceManifestDigest":digest,"specManifestDigest":digest,
        "sourcePlanPath":".legion-cli/workflow/assurance-plan.yaml","sourcePlanSha256":digest,
        "sourceMethodKey":"method","sourceMethodSha256":digest,"criterionId":"AC-01","methodId":"price-method",
        "validatorId":"native-price","assetEntryId":"local-json","assetEntryDigest":"a".repeat(64)});
    vec![
        ("workflowBoard.bindCliComponentAssurance", bind),
        ("workflowBoard.runCliComponentAssurance", run),
    ]
}

async fn pair(
    server: &RunningServer,
    scopes: &[&str],
) -> Result<(WsTestClient, String), Box<dyn std::error::Error>> {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    let credential = {
        let store = SqliteStore::open(&server.paths().db_path)?;
        issue_pairing_token_with_conn(
            store.connection(),
            &IssuePairingTokenInput {
                scopes: scopes.iter().map(|scope| (*scope).into()).collect(),
                ..IssuePairingTokenInput::default()
            },
            now,
        )?
        .credential
    };
    let response = reqwest::Client::new()
        .post(format!("{}/api/auth/pair", server.origin()))
        .json(&json!({"token":credential,"clientLabel":"Assurance transport fixture"}))
        .send()
        .await?;
    assert_eq!(response.status(), 200);
    let response: Value = response.json().await?;
    let socket = WsTestClient::connect(
        server.addr(),
        &format!(
            "/ws?orchestrationProtocol=2&wsTicket={}",
            response["accessToken"].as_str().ok_or("paired token")?
        ),
    )
    .await?;
    Ok((
        socket,
        response["sessionId"]
            .as_str()
            .ok_or("paired session")?
            .into(),
    ))
}
