use super::{TestResult, WsTestClient, call_unary, start_product_host_fixture};
use legion_persistence::{
    SqliteStore,
    auth_mutations::{IssueSessionInput, issue_scoped_session, revoke_session},
};
use serde_json::{Value, json};

const MUTATIONS: [&str; 3] = [
    "workflowBoard.proposeDecisionRevision",
    "workflowBoard.acceptDecisionRevision",
    "workflowBoard.withdrawDecisionRevision",
];

async fn denied(client: &mut WsTestClient, prefix: &str, expected: &str) -> TestResult {
    for (index, method) in MUTATIONS.iter().enumerate() {
        let error = call_unary(client, &format!("{prefix}-{index}"), method, json!({}))
            .await
            .expect_err("decision revisions require current human operate authority");
        assert!(error.to_string().contains(expected), "{error}");
    }
    Ok(())
}

#[tokio::test]
async fn native_decision_revision_transport_preserves_read_scope_and_human_authority() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    let created=call_unary(&mut human,"revision-create","workflowBoard.createCard",json!({"projectId":"proj-product","title":"Business rule","brief":"Keep the accepted ownership rule"})).await?;
    let card = created["cardId"].as_str().ok_or("card")?;
    let store = SqliteStore::open(&server.paths().db_path)?;
    let read = issue_scoped_session(
        store.connection(),
        IssueSessionInput {
            subject: Some("revision-reader".into()),
            scopes: vec!["orchestration:read".into()],
            ..Default::default()
        },
    )?;
    let mut reader = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", read.token),
    )
    .await?;
    let scope = json!({"projectId":"proj-product","cardId":card,"decisionId":"owner"});
    let history = call_unary(
        &mut reader,
        "revision-history",
        "workflowBoard.decisionRevisionHistory",
        scope.clone(),
    )
    .await?;
    assert_eq!(
        history,
        json!({"receipts":[],"truncated":false,"requiresImpactReview":false})
    );
    let preview=call_unary(&mut reader,"revision-preview","workflowBoard.previewDecisionRevision",json!({"projectId":"proj-product","cardId":card,"decisionId":"owner","proposedAnswer":"Team B","reason":"Inspect downstream ownership changes"})).await.expect_err("a read-only preview must not manufacture an accepted Product basis");
    assert!(
        preview
            .to_string()
            .contains("No current locally accepted Product decision basis"),
        "{preview}"
    );
    denied(&mut reader, "revision-reader", "orchestration:operate").await?;
    denied(&mut agent, "revision-agent", "client:interactive").await?;
    prove_current_dispatch(&mut human, card, &created["revision"]).await?;
    let operator = issue_scoped_session(
        store.connection(),
        IssueSessionInput {
            subject: Some("revision-operator".into()),
            scopes: vec!["orchestration:operate".into()],
            ..Default::default()
        },
    )?;
    let mut revoked = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", operator.token),
    )
    .await?;
    assert!(revoke_session(store.connection(), &operator.session_id)?);
    let failure=call_unary(&mut revoked,"revision-revoked","workflowBoard.withdrawDecisionRevision",json!({"projectId":"proj-product","cardId":card,"proposalId":"missing","expectedProposalDigest":"sha256:missing","commandId":"revoked-write"})).await.expect_err("revoked sessions cannot settle a proposal");
    assert!(
        failure.to_string().contains("authenticated human session"),
        "{failure}"
    );
    assert_eq!(
        store.connection().query_row(
            "SELECT COUNT(*) FROM workflow_board_decision_revision_proposals",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    assert_eq!(
        store.connection().query_row(
            "SELECT COUNT(*) FROM workflow_board_decision_revision_settlements",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    let after = call_unary(
        &mut human,
        "revision-after",
        "workflowBoard.getCard",
        json!({"projectId":"proj-product","cardId":card}),
    )
    .await?;
    assert_eq!(after["revision"], created["revision"]);
    drop(store);
    server.shutdown().await?;
    Ok(())
}

async fn prove_current_dispatch(
    human: &mut WsTestClient,
    card: &str,
    revision: &Value,
) -> TestResult {
    let subject = json!({"schemaVersion":1,"projectId":"proj-product","cardId":card,"decisionId":"owner","expectedRevision":revision,"acceptedBaselineId":"none","acceptedBaselineDigest":"none","previousAnswer":"Team A","proposedAnswer":"Team B","reason":"Inspect downstream ownership changes","sourceBindingDigest":"none","affectedWork":[],"impactDigest":"none","proposalDigest":"none"});
    let refused = call_unary(
        human,
        "revision-human-propose",
        MUTATIONS[0],
        json!({"commandId":"no-invented-basis","subject":subject}),
    )
    .await
    .expect_err("authenticated dispatch still requires the exact native Product basis");
    assert!(
        refused
            .to_string()
            .contains("No current locally accepted Product decision basis"),
        "{refused}"
    );
    for (index, method) in MUTATIONS[1..].iter().enumerate() {
        let refused=call_unary(human,&format!("revision-human-settle-{index}"),method,json!({"projectId":"proj-product","cardId":card,"proposalId":"missing","expectedProposalDigest":"none","commandId":format!("missing-{index}")})).await.expect_err("authenticated dispatch cannot invent a proposal");
        assert!(
            refused
                .to_string()
                .contains("Exact decision revision proposal is unavailable"),
            "{refused}"
        );
    }
    Ok(())
}
