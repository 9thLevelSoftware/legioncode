use legion_persistence::auth_mutations::{IssueSessionInput, IssuedSession, issue_scoped_session};
use legion_persistence::sqlite::SqliteStore;
use legion_persistence::workflow_board_repo::types::{
    LinkStageRunThreadInput, UpsertStageRunInput,
};
use legion_persistence::workflow_board_repo::{
    link_stage_run_thread, upsert_or_get_stage_run_by_launch_key,
};
use reqwest::Client;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::{TestResult, call_unary, start_product_host_fixture};

const THREAD: &str = "thread-delegated-spec";
const RUN: &str = "run-delegated-spec";
const NOW: &str = "2026-11-24T12:00:00Z";

#[tokio::test]
async fn native_decision_graph_websocket_enforces_authority_and_exact_revision() -> TestResult {
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    let created=call_unary(&mut human,"graph-create","workflowBoard.createCard",json!({"projectId":"proj-product","title":"Decision graph","brief":"Preserve current storage behavior","sourceType":"idea","assistanceMode":"guided"})).await?;
    let card = created["cardId"].as_str().ok_or("card")?;
    let opened = call_unary(
        &mut human,
        "graph-open",
        "workflowBoard.exploreStep",
        json!({"cardId":card,"expectedRevision":created["revision"],"action":"step"}),
    )
    .await?;
    let decisions = opened["decisions"].as_array().ok_or("decisions")?;
    assert!(decisions.len() >= 2);
    let first = decisions[0]["id"].as_str().ok_or("decision")?;
    let nodes:Vec<_>=decisions.iter().enumerate().map(|(index,decision)|json!({"decisionId":decision["id"],"kind":"design","blocking":true,"prerequisiteIds":if index==1 {vec![first]} else {vec![]}})).collect();
    let input = json!({"cardId":card,"expectedRevision":opened["revision"],"graph":{"schemaVersion":"legioncode-decisions/v1","nodes":nodes}});
    let denied = call_unary(
        &mut agent,
        "graph-agent",
        "workflowBoard.setDecisionGraph",
        input.clone(),
    )
    .await
    .expect_err("agent cannot author a consequential decision graph");
    assert!(denied.to_string().contains("client:interactive"));
    let recorded = call_unary(
        &mut human,
        "graph-set",
        "workflowBoard.setDecisionGraph",
        input.clone(),
    )
    .await?;
    assert_eq!(recorded["graph"], input["graph"]);
    assert_eq!(recorded["recordedBy"], "product-reviewer");
    assert!(
        recorded["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:"))
    );
    let scope = json!({"cardId":card,"projectId":"proj-product"});
    let loaded = call_unary(
        &mut human,
        "graph-get",
        "workflowBoard.getDecisionGraph",
        scope.clone(),
    )
    .await?;
    assert_eq!(loaded, recorded);
    let duplicate = call_unary(
        &mut human,
        "graph-duplicate",
        "workflowBoard.setDecisionGraph",
        input.clone(),
    )
    .await
    .expect_err("replaying a stale mutation must preserve the original graph");
    assert!(
        duplicate
            .to_string()
            .to_ascii_lowercase()
            .contains("revision"),
        "{duplicate}"
    );
    assert_eq!(
        call_unary(
            &mut human,
            "graph-after-duplicate",
            "workflowBoard.getDecisionGraph",
            scope
        )
        .await?,
        recorded
    );
    let store = SqliteStore::open(&server.paths().db_path)?;
    store.connection().execute("UPDATE auth_sessions SET scopes='[\"orchestration:read\"]' WHERE subject='product-reviewer'",[])?;
    let mut changed = input;
    changed["expectedRevision"] = recorded["cardRevision"].clone();
    let revoked = call_unary(
        &mut human,
        "graph-revoked",
        "workflowBoard.setDecisionGraph",
        changed,
    )
    .await
    .expect_err("revoked operate scope must not mutate a graph");
    assert!(
        revoked.to_string().contains("orchestration:operate")
            || revoked.to_string().contains("operate grant"),
        "{revoked}"
    );
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn seed_running_spec(conn: &Connection, card: &str, revision: i64) -> TestResult {
    upsert_or_get_stage_run_by_launch_key(
        conn,
        &UpsertStageRunInput {
            id: RUN,
            card_id: card,
            stage: "spec",
            task_id: None,
            attempt: 1,
            stable_launch_key: "delegated-spec-launch",
            card_revision: revision,
            provider_instance_id: "devReplay",
            model: "dev-replay",
            model_options_json: None,
            runtime_mode: "full-access",
            interaction_mode: "default",
            workspace_strategy_json: r#"{"type":"root"}"#,
            worktree_path: None,
            branch: None,
            brief_digest: None,
        },
        NOW,
    )?;
    link_stage_run_thread(
        conn,
        &LinkStageRunThreadInput {
            id: RUN,
            status: "running",
            thread_id: Some(THREAD),
            workflow_run_id: None,
            worktree_path: None,
            branch: None,
            last_error: None,
            ended_at: None,
        },
        NOW,
    )?;
    Ok(())
}

fn issue(
    conn: &Connection,
    subject: &str,
    label: &str,
) -> Result<IssuedSession, Box<dyn std::error::Error>> {
    Ok(issue_scoped_session(
        conn,
        IssueSessionInput::default()
            .with_subject(subject)
            .with_label(label)
            .with_scopes(vec!["orchestration:operate".to_owned()]),
    )?)
}

async fn propose(
    http: &Client,
    origin: &str,
    session: &IssuedSession,
    args: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(http
        .post(format!("{origin}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("x-legioncode-thread-id", THREAD)
        .bearer_auth(&session.token)
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"legion_workflow_board_propose","arguments":args
            }}),
        )
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

fn decision_record<'a>(result: &'a Value, id: &str) -> Option<&'a Value> {
    result["decisions"]
        .as_array()?
        .iter()
        .find(|row| row["id"] == id)
}

async fn record_unresolved_followup(
    human: &mut super::WsTestClient,
    agent: &mut super::WsTestClient,
    card: &str,
    decision: &str,
    opened: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let input = json!({"cardId":card,"decisionId":decision,"expectedRevision":opened["revision"],"followup":{"kind":"deferred","owner":"Release maintainer","revisitWhen":"After storage probe","affectedWork":["Storage implementation"]}});
    let denied = call_unary(
        agent,
        "followup-agent-denied",
        "workflowBoard.recordDecisionFollowup",
        input.clone(),
    )
    .await
    .expect_err("agent cannot change a human's decision follow-up");
    assert!(denied.to_string().contains("client:interactive"));
    let recorded = call_unary(
        human,
        "followup-record",
        "workflowBoard.recordDecisionFollowup",
        input,
    )
    .await?;
    let row = decision_record(&recorded, decision).ok_or("follow-up decision")?;
    assert_eq!(row["status"], "unresolved");
    assert!(row["answer"].is_null());
    assert_eq!(row["followup"]["recordedBy"], "product-reviewer");
    assert_eq!(row["followup"]["cardRevision"], recorded["revision"]);
    assert_eq!(row["followup"]["content"]["owner"], "Release maintainer");
    assert!(
        recorded["exploration"]["unresolvedIds"]
            .as_array()
            .ok_or("unresolved IDs")?
            .contains(&json!(decision))
    );
    Ok(recorded)
}

#[tokio::test]
async fn decision_delegation_consumes_only_the_granted_agent_session_over_mcp() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let (server, mut human, mut agent_ws) = start_product_host_fixture(tmp.path()).await?;
    let created = call_unary(
        &mut human,
        "delegation-create",
        "workflowBoard.createCard",
        json!({
            "projectId":"proj-product","title":"Shared trips","brief":"Plan shared trips",
            "sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"guided"
        }),
    )
    .await?;
    let card = created["cardId"].as_str().ok_or("created card ID")?;
    let opened = call_unary(
        &mut human,
        "delegation-open",
        "workflowBoard.exploreStep",
        json!({
            "cardId":card,"expectedRevision":created["revision"],"action":"step"
        }),
    )
    .await?;
    let decision = opened["decisions"][0]["id"]
        .as_str()
        .ok_or("open decision")?;
    let followed =
        record_unresolved_followup(&mut human, &mut agent_ws, card, decision, &opened).await?;
    let advice = call_unary(
        &mut human,
        "delegation-advice",
        "workflowBoard.exploreStep",
        json!({
            "cardId":card,"expectedRevision":followed["revision"],"answers":[
                {"decisionId":decision,"action":"recommend","answer":"SQLite"}
            ]
        }),
    )
    .await?;
    assert!(decision_record(&advice, decision).ok_or("recommended decision")?["answer"].is_null());
    let store = SqliteStore::open(&server.paths().db_path)?;
    let conn = store.connection();
    seed_running_spec(
        conn,
        card,
        advice["revision"].as_i64().ok_or("advice revision")?,
    )?;
    let agent = issue(conn, &format!("thread:{THREAD}"), "Selected Spec agent")?;
    let wrong = issue(conn, &format!("thread:{THREAD}"), "Other Spec session")?;
    let ambient = issue(conn, "ambient-client", "Ambient client")?;

    let read = "workflowBoard.getDecisionDelegations";
    let scope = json!({"cardId":card,"stageRunId":RUN});
    let denied = call_unary(&mut agent_ws, "delegation-denied", read, scope.clone())
        .await
        .expect_err("agents may not read the human's grants");
    assert!(denied.to_string().contains("client:interactive"));
    let discovered = call_unary(&mut human, "delegation-list", read, scope.clone()).await?;
    assert_eq!(discovered["threadId"], THREAD);
    let sessions = discovered["eligibleSessions"]
        .as_array()
        .ok_or("eligible sessions")?;
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions.contains(&json!({"sessionId":agent.session_id,"label":"Selected Spec agent"}))
    );
    let grant = call_unary(&mut human,"delegation-grant","workflowBoard.manageDecisionDelegation",json!({
        "type":"grant","cardId":card,"decisionId":decision,"expectedRevision":advice["revision"],
        "expectedRecommendation":"SQLite","stageRunId":RUN,"granteeSessionId":agent.session_id
    })).await?;
    assert_eq!(grant["grantedBy"], "product-reviewer");
    let args = json!({"cardId":card,"stage":"spec","kind":"explore","expectedRevision":advice["revision"],
        "delegatedDecision":{"grantId":grant["grantId"],"grantVersion":grant["grantVersion"]}
    });
    let http = Client::builder().no_proxy().build()?;
    for refused in [&wrong, &ambient] {
        let result = propose(&http, server.origin(), refused, &args).await?;
        assert_eq!(result["result"]["isError"], true, "{result}");
        assert!(
            result.to_string().contains("no longer authorizes"),
            "{result}"
        );
    }
    let applied = propose(&http, server.origin(), &agent, &args).await?;
    assert_eq!(applied["result"]["isError"], false, "{applied}");
    let resolution = &applied["result"]["structuredContent"];
    assert_eq!(
        decision_record(resolution, decision).ok_or("resolved decision")?["answer"],
        "SQLite"
    );
    let settled = call_unary(&mut human, "delegation-used", read, scope).await?;
    assert_eq!(settled["grants"][0]["status"], "used");
    assert_eq!(settled["grants"][0]["grant"]["grantId"], grant["grantId"]);
    let replay = propose(&http, server.origin(), &agent, &args).await?;
    assert_eq!(replay["result"]["isError"], true, "{replay}");
    drop(store);
    server.shutdown().await?;
    Ok(())
}
