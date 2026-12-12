use super::*;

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
            .contains("session no longer grants orchestration:operate")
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
