use super::*;

pub(super) async fn assert_project_decision_queue(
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

pub(super) async fn assert_product_intent_portability(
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

pub(super) async fn assert_project_release_identity(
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
