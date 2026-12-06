use super::*;

const AUTHENTICATED_METHODS: [&str; 4] = [
    "workflowBoard.approveSpec",
    "workflowBoard.approvePlan",
    "workflowBoard.approveDelivery",
    "workflowBoard.selectAcceptanceMethod",
];

#[tokio::test]
async fn formal_approvals_keep_actor_and_recheck_connected_session_authority() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (server, mut client, mut agent) = start_product_host_fixture(tmp.path()).await?;
    for method in AUTHENTICATED_METHODS {
        let denied = call_unary(&mut agent, method, method, json!({}))
            .await
            .expect_err("formal approvals require a human");
        assert!(denied.to_string().contains("client:interactive"));
    }
    let created=call_unary(&mut client,"create-approved","workflowBoard.createCard",json!({"projectId":"proj-product","title":"Approved change","brief":"Preserve authenticated approval provenance"})).await?;
    let card = created["cardId"].as_str().ok_or("card ID")?;
    let specified=call_unary(&mut client,"specify-approved","workflowBoard.updateSpec",json!({"cardId":card,"expectedRevision":created["revision"],"acceptanceCriteria":[{"id":"AC-01","text":"Approval identifies the authenticated human"}]})).await?;
    let approved = call_unary(
        &mut client,
        "approve-known-actor",
        "workflowBoard.approveSpec",
        json!({"cardId":card,"expectedRevision":specified["revision"]}),
    )
    .await?;
    assert_eq!(approved["specApproval"]["approvedBy"], "product-reviewer");
    let store = SqliteStore::open(&server.paths().db_path)?;
    let reviewer_session: String = store.connection().query_row(
        "SELECT session_id FROM auth_sessions WHERE subject='product-reviewer'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        approved["specApproval"]["approvedSession"],
        reviewer_session
    );
    let approved = approve_known_plan(&mut client, card, &approved["revision"]).await?;
    assert_eq!(approved["planApproval"]["approvedBy"], "product-reviewer");
    assert_eq!(
        approved["planApproval"]["approvedSession"],
        reviewer_session
    );
    let catalog = &approved["card"]["acceptanceMethodCatalogIdentity"];
    assert_eq!(catalog["methods"][0]["methodId"], "inspect-output");
    let selection_request = json!({
        "commandId":"select-observation-method",
        "cardId":card,
        "expectedRevision":approved["revision"],
        "expectedPlanApprovalId":approved["planApproval"]["id"],
        "catalogDigest":catalog["catalogDigest"],
        "criterionId":"AC-01",
        "methodId":"inspect-output",
        "methodDigest":catalog["methods"][0]["methodDigest"]
    });
    let selected = call_unary(
        &mut client,
        "select-known-actor",
        "workflowBoard.selectAcceptanceMethod",
        selection_request.clone(),
    )
    .await?;
    assert_eq!(selected["selection"]["selectedBy"], "product-reviewer");
    assert_eq!(selected["selection"]["selectedSession"], reviewer_session);
    assert_eq!(
        selected["selection"]["planApprovalId"],
        approved["planApproval"]["id"]
    );
    assert_eq!(
        selected["selection"]["methodDigest"],
        selection_request["methodDigest"]
    );
    assert_eq!(
        selected["card"]["revision"],
        selected["selection"]["cardRevision"]
    );
    assert!(
        (selected["card"]["revision"].as_u64().unwrap_or_default())
            > approved["revision"].as_u64().unwrap_or_default()
    );
    assert_rejects_expired_connections(
        &store,
        &server,
        card,
        &selected["card"]["revision"],
        &selection_request,
    )
    .await?;

    assert_approval_provenance(&store, card, &reviewer_session)?;
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn assert_approval_provenance(
    store: &SqliteStore,
    card: &str,
    reviewer_session: &str,
) -> TestResult {
    assert_eq!(
        store.connection().query_row(
            "SELECT approved_by FROM workflow_board_approvals WHERE card_id=?1",
            [card],
            |row| row.get::<_, String>(0)
        )?,
        "product-reviewer"
    );
    assert_eq!(
        store.connection().query_row(
            "SELECT COUNT(*) FROM workflow_board_approvals WHERE card_id=?1",
            [card],
            |row| row.get::<_, u64>(0)
        )?,
        2
    );
    assert_eq!(store.connection().query_row(
        "SELECT COUNT(*) FROM workflow_board_approvals WHERE card_id=?1 AND json_extract(metadata_json,'$.approvedSession')=?2",
        rusqlite::params![card, reviewer_session],
        |row| row.get::<_, u64>(0)
    )?, 2);
    Ok(())
}

async fn assert_rejects_expired_connections(
    store: &SqliteStore,
    server: &RunningServer,
    card: &str,
    revision: &Value,
    selection_request: &Value,
) -> TestResult {
    for revoked in [false, true] {
        let operator = issue_scoped_session(
            store.connection(),
            IssueSessionInput {
                subject: Some("formal-approver".into()),
                scopes: vec!["orchestration:operate".into()],
                ..IssueSessionInput::default()
            },
        )?;
        let mut socket = WsTestClient::connect(
            server.addr(),
            &format!("/ws?orchestrationProtocol=2&wsTicket={}", operator.token),
        )
        .await?;
        if revoked {
            assert!(revoke_session(store.connection(), &operator.session_id)?);
        } else {
            store.connection().execute(
                "UPDATE auth_sessions SET scopes='[\"orchestration:read\"]' WHERE session_id=?1",
                [operator.session_id.as_str()],
            )?;
        }
        for method in AUTHENTICATED_METHODS {
            let payload = if method == "workflowBoard.selectAcceptanceMethod" {
                selection_request.clone()
            } else {
                json!({"cardId":card,"expectedRevision":revision})
            };
            let denied = call_unary(&mut socket, method, method, payload)
                .await
                .expect_err("cached socket authority cannot approve or choose a method");
            assert!(
                denied
                    .to_string()
                    .contains("approval session no longer grants"),
                "{denied}"
            );
        }
    }
    Ok(())
}

async fn approve_known_plan(
    client: &mut WsTestClient,
    card: &str,
    revision: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let updated=call_unary(client,"prepare-known-plan","workflowBoard.updatePlan",json!({
        "cardId":card,"expectedRevision":revision,
        "lenses":[
            {"lens":"ux","applicable":false,"reason":"No interface change"},
            {"lens":"functional","applicable":true,"summary":"Preserve AC-01"},
            {"lens":"architecture","applicable":true,"summary":"Keep native authority"},
            {"lens":"quality","applicable":true,"summary":"Inspect current output"},
            {"lens":"infrastructure","applicable":false,"reason":"No infrastructure"},
            {"lens":"delivery","applicable":true,"summary":"Approve current change"}
        ],
        "alternatives":[{"id":"a1","title":"Keep native path","summary":"Reuse current approval service","tradeoffs":"No extra engine"},{"id":"a2","title":"Separate approval path","summary":"Duplicate lifecycle","tradeoffs":"More synchronization"}],
        "selectedAlternativeId":"a1","selectionRationale":"Keep one authority",
        "strategy":"outcomes","granularity":"balanced",
        "tasks":[{"taskId":"T-1","title":"Inspect","filesAllowed":["README.md"],"verificationCommands":[["git","status"]],"testingMethod":"regression-first"}],
        "checks":[{"id":"check-1","argv":["git","status"]}],
        "acMappings":[],
        "acceptanceMethodCatalog":[{"criterionId":"AC-01","methods":[
            {"id":"inspect-output","kind":"manual","taskIds":["T-1"],"mapping":{
                "criterionId":"AC-01","method":"manual","acceptanceProcedure":{
                    "id":"in-person","procedure":"Inspect the target output",
                    "expectedObservation":{"kind":"observation","text":"The output includes its current author"},
                    "phase":"preDelivery","boundary":"real","fixtures":[]
                }
            }}
        ]}]
    })).await?;
    call_unary(
        client,
        "approve-known-plan",
        "workflowBoard.approvePlan",
        json!({"cardId":card,"expectedRevision":updated["revision"]}),
    )
    .await
}
