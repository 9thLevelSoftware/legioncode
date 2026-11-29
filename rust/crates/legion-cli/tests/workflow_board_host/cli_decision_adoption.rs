use super::{TestResult, WsTestClient, call_unary, start_product_host_fixture};
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    sqlite::SqliteStore,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[tokio::test]
async fn structured_source_graph_adoption_requires_explicit_owner_and_fresh_native_answers()
-> TestResult {
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    let workspace = temp.path().join("product-repo");
    write_source(&workspace)?;
    let store = SqliteStore::open(&server.paths().db_path)?;
    reject_pending_sources(&mut human, &workspace, store.connection()).await?;
    let preview = call_unary(
        &mut human,
        "graph-source-preview",
        "workflowBoard.previewCliImport",
        json!({"projectId":"proj-product","specId":"spec-supported"}),
    )
    .await?;
    assert_eq!(
        preview["adoptionCompatibility"]["verdict"], "supportedDraft",
        "{}",
        preview["adoptionCompatibility"]
    );
    let adopted=call_unary(&mut human,"graph-source-draft","workflowBoard.adoptAssessedCliDraft",json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":preview["specManifest"][0]["preparationReview"]["nativePreparationProposal"]},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]})).await?;
    let read = issue_scoped_session(
        store.connection(),
        IssueSessionInput::default()
            .with_subject("client:graph-read")
            .with_scopes(["orchestration:read"]),
    )?;
    let mut readonly = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", read.token),
    )
    .await?;
    let mapped = map_source(
        &mut human,
        &mut agent,
        &mut readonly,
        &adopted,
        store.connection(),
        &workspace,
        &server,
    )
    .await?;
    resolve_native(&mut human, &adopted, &mapped, &preview).await?;
    drop(store);
    server.shutdown().await?;
    Ok(())
}

async fn reject_pending_sources(
    human: &mut WsTestClient,
    workspace: &Path,
    conn: &rusqlite::Connection,
) -> TestResult {
    let prep_path = workspace.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let spec_path = workspace.join(".legion-cli/specs/spec-supported/SPEC.md");
    let discuss_path = workspace.join(".legion-cli/discuss/DISCUSS.md");
    let context_path = workspace.join(".legion-cli/specs/spec-supported/context.md");
    let prep = fs::read(&prep_path)?;
    let spec = fs::read_to_string(&spec_path)?;
    let discuss = fs::read_to_string(&discuss_path)?;
    let context = fs::read(&context_path)?;
    for scenario in 0..5 {
        let mut model: Value = serde_json::from_slice(&prep)?;
        let mut selected = frontmatter(&spec)?;
        let mut canonical = frontmatter(&discuss)?;
        match scenario {
            0 => model["assessment"]["unresolvedDecisions"] = json!(["UNKNOWN"]),
            1 => {
                selected["decisions"][0]["planning"]["blocking"] = json!(false);
                canonical["decisions"] = selected["decisions"].clone();
            }
            2 => {
                selected["decisions"][0]["planning"]["resolution"]["disposition"] =
                    json!("deferred");
                canonical["decisions"] = selected["decisions"].clone();
            }
            3 => {
                selected["decisions"][0]["planning"]["prerequisiteIds"] = json!(["D2"]);
                canonical["decisions"] = selected["decisions"].clone();
            }
            _ => fs::write(&context_path, b"Unrelated stale artifact")?,
        }
        fs::write(&prep_path, serde_json::to_vec(&model)?)?;
        fs::write(&spec_path, format!("---\n{selected}\n---\nContext.\n"))?;
        fs::write(&discuss_path, format!("---\n{canonical}\n---\n"))?;
        let preview = call_unary(
            human,
            "pending-source-refusal",
            "workflowBoard.previewCliImport",
            json!({"projectId":"proj-product","specId":"spec-supported"}),
        )
        .await?;
        assert_eq!(
            preview["adoptionCompatibility"]["verdict"], "unsupported",
            "scenario {scenario}"
        );
        let input = json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":preview["specManifest"][0]["preparationReview"]["nativePreparationProposal"]},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]});
        assert!(
            call_unary(
                human,
                "pending-source-takeover-refusal",
                "workflowBoard.adoptAssessedCliDraft",
                input
            )
            .await
            .is_err()
        );
        let cards: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |r| {
            r.get(0)
        })?;
        assert_eq!(cards, 0);
        fs::write(&context_path, &context)?;
    }
    fs::write(prep_path, prep)?;
    fs::write(spec_path, spec)?;
    fs::write(discuss_path, discuss)?;
    Ok(())
}

pub(super) fn frontmatter(text: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let raw = text
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---"))
        .ok_or("fixture frontmatter")?
        .0;
    Ok(serde_json::from_str(raw)?)
}

pub(super) fn write_source(workspace: &Path) -> TestResult {
    super::source::write(workspace)?;
    let rows = json!([{"id":"D1","statement":"Source fact","status":"accepted","planning":{"id":"D1","name":"Fact","question":"Is the boundary local?","kind":"fact","blocking":true,"prerequisiteIds":[],"evidence":[{"kind":"user_report","statement":"Source historical report"}],"options":[],"resolution":{"disposition":"answered","response":"Source historical fact","resolvedAt":"2026-11-28T01:02:03Z"}}},{"id":"D2","statement":"Source design","status":"accepted","planning":{"id":"D2","name":"Design","question":"Which boundary?","kind":"design","blocking":true,"prerequisiteIds":["D1"],"evidence":[],"options":[],"resolution":{"disposition":"answered","response":"Source historical design","resolvedAt":"2026-11-28T01:02:03Z"}}}]);
    let spec = workspace.join(".legion-cli/specs/spec-supported/SPEC.md");
    let original = fs::read_to_string(&spec)?;
    fs::write(
        spec,
        original.replace("\"decisions\":[]", &format!("\"decisions\":{rows}")),
    )?;
    let discuss = json!({"schemaVersion":"legion-cli-discuss/v1","decisions":rows});
    fs::write(
        workspace.join(".legion-cli/discuss/DISCUSS.md"),
        format!("---\n{discuss}\n---\n"),
    )?;
    let path = workspace.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let mut preparation: Value = serde_json::from_slice(&fs::read(&path)?)?;
    preparation["assessment"]["unresolvedDecisions"] = json!(["D1", "D2"]);
    fs::write(path, serde_json::to_vec(&preparation)?)?;
    Ok(())
}

async fn map_source(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    readonly: &mut WsTestClient,
    adopted: &Value,
    conn: &rusqlite::Connection,
    workspace: &Path,
    server: &legion_cli::serve::RunningServer,
) -> Result<Value, Box<dyn std::error::Error>> {
    let scope = json!({"projectId":"proj-product","cardId":adopted["cardId"]});
    let preview = call_unary(
        human,
        "decision-preflight",
        "workflowBoard.previewCliDecisionAdoption",
        scope.clone(),
    )
    .await?;
    assert_eq!(preview["verdict"], "adoptable");
    assert_eq!(preview["authority"], "unverifiedSource");
    assert_eq!(preview["requiresNativeResolution"], true);
    assert_eq!(preview["proposal"]["graph"]["nodes"][0]["kind"], "fact");
    assert_eq!(
        preview["proposal"]["graph"]["nodes"][1]["prerequisiteIds"],
        json!(["D1"])
    );
    assert_eq!(
        preview["proposal"]["decisions"][0]["planning"]["resolution"]["response"],
        "Source historical fact"
    );
    assert_eq!(
        call_unary(
            readonly,
            "decision-preflight-read",
            "workflowBoard.previewCliDecisionAdoption",
            scope
        )
        .await?,
        preview
    );
    assert_unseeded(conn)?;
    let input = json!({"projectId":"proj-product","cardId":adopted["cardId"],"expectedRevision":preview["cardRevision"],"expectedSpecManifestDigest":preview["specManifestDigest"],"expectedAdoptionDigest":preview["adoptionDigest"]});
    reject_adoption(human, agent, readonly, &input).await?;
    reject_revoked(server, conn, &input).await?;
    let path = workspace.join(".legion-cli/tasks/task.md");
    let original = fs::read_to_string(&path)?;
    fs::write(&path, format!("{original}\nDrift.\n"))?;
    assert!(
        call_unary(
            human,
            "decision-source-drift",
            "workflowBoard.adoptCliDecisionGraph",
            input.clone()
        )
        .await
        .is_err()
    );
    assert_unseeded(conn)?;
    fs::write(path, original)?;
    let (preview, input) = generic_equal_graph(human, adopted, &preview).await?;
    let mapped = call_unary(
        human,
        "decision-adopt",
        "workflowBoard.adoptCliDecisionGraph",
        input.clone(),
    )
    .await?;
    assert_eq!(mapped["graphDigest"], preview["graphDigest"]);
    assert_eq!(mapped["recordedBy"], "product-reviewer");
    assert!(mapped.get("recordedBySession").is_none());
    let mapped_preview = call_unary(
        human,
        "decision-mapped-preview",
        "workflowBoard.previewCliDecisionAdoption",
        json!({"projectId":"proj-product","cardId":adopted["cardId"]}),
    )
    .await?;
    assert_eq!(mapped_preview["mappedGraphDigest"], mapped["graphDigest"]);
    assert_eq!(mapped_preview["requiresNativeResolution"], true);
    let unresolved:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_decisions WHERE status='unresolved' AND answer IS NULL",[],|r|r.get(0))?;
    assert_eq!(unresolved, 2);
    assert!(
        call_unary(
            human,
            "decision-stale-action",
            "workflowBoard.adoptCliDecisionGraph",
            input
        )
        .await
        .is_err()
    );
    Ok(mapped)
}

async fn generic_equal_graph(
    human: &mut WsTestClient,
    adopted: &Value,
    source: &Value,
) -> Result<(Value, Value), Box<dyn std::error::Error>> {
    let opened=call_unary(human,"decision-generic-seed","workflowBoard.exploreStep",json!({"cardId":adopted["cardId"],"expectedRevision":source["cardRevision"],"action":"step","continueRound":true,"answers":[{"decisionId":"D1","action":"unsure"},{"decisionId":"D2","action":"unsure"}]})).await?;
    call_unary(human,"decision-generic-graph","workflowBoard.setDecisionGraph",json!({"cardId":adopted["cardId"],"expectedRevision":opened["revision"],"graph":source["proposal"]["graph"]})).await?;
    let preview = call_unary(
        human,
        "decision-generic-preview",
        "workflowBoard.previewCliDecisionAdoption",
        json!({"projectId":"proj-product","cardId":adopted["cardId"]}),
    )
    .await?;
    assert_eq!(preview["existingGraphDigest"], preview["graphDigest"]);
    assert_eq!(preview["mappedGraphDigest"], Value::Null);
    let input = json!({"projectId":"proj-product","cardId":adopted["cardId"],"expectedRevision":preview["cardRevision"],"expectedSpecManifestDigest":preview["specManifestDigest"],"expectedAdoptionDigest":preview["adoptionDigest"]});
    Ok((preview, input))
}

async fn reject_adoption(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    readonly: &mut WsTestClient,
    input: &Value,
) -> TestResult {
    let denied = call_unary(
        agent,
        "decision-owner",
        "workflowBoard.adoptCliDecisionGraph",
        input.clone(),
    )
    .await
    .expect_err("Only owner client may adopt source graph");
    assert!(
        denied.to_string().contains("client:interactive"),
        "{denied}"
    );
    let denied = call_unary(
        readonly,
        "decision-read",
        "workflowBoard.adoptCliDecisionGraph",
        input.clone(),
    )
    .await
    .expect_err("Operate required");
    assert!(
        denied.to_string().contains("orchestration:operate"),
        "{denied}"
    );
    let mut stale = input.clone();
    stale["expectedAdoptionDigest"] = json!(format!("sha256:{}", "0".repeat(64)));
    assert!(
        call_unary(
            human,
            "decision-digest",
            "workflowBoard.adoptCliDecisionGraph",
            stale
        )
        .await
        .is_err()
    );
    let mut cross = input.clone();
    cross["projectId"] = json!("proj-restored");
    let denied = call_unary(
        human,
        "decision-project",
        "workflowBoard.adoptCliDecisionGraph",
        cross,
    )
    .await
    .expect_err("Project must own the card");
    assert!(denied.to_string().contains("another project"), "{denied}");
    let mut forged = input.clone();
    forged["graph"] = json!({"nodes":[]});
    assert!(
        call_unary(
            human,
            "decision-downgrade",
            "workflowBoard.adoptCliDecisionGraph",
            forged
        )
        .await
        .is_err()
    );
    Ok(())
}

fn assert_unseeded(conn: &rusqlite::Connection) -> TestResult {
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_decisions", [], |r| {
        r.get(0)
    })?;
    assert_eq!(rows, 0);
    let graphs: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_decision_graphs",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(graphs, 0);
    Ok(())
}

async fn reject_revoked(
    server: &legion_cli::serve::RunningServer,
    conn: &rusqlite::Connection,
    input: &Value,
) -> TestResult {
    let session = issue_scoped_session(
        conn,
        IssueSessionInput::default()
            .with_subject("client:graph-revoked")
            .with_scopes(["orchestration:operate"]),
    )?;
    let mut socket = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", session.token),
    )
    .await?;
    assert!(legion_persistence::auth_mutations::revoke_session(
        conn,
        &session.session_id
    )?);
    assert!(
        call_unary(
            &mut socket,
            "decision-revoked",
            "workflowBoard.adoptCliDecisionGraph",
            input.clone()
        )
        .await
        .is_err()
    );
    Ok(())
}

async fn resolve_native(
    human: &mut WsTestClient,
    adopted: &Value,
    mapped: &Value,
    source: &Value,
) -> TestResult {
    let card = &adopted["cardId"];
    let mut confirm = json!({"projectId":"proj-product","cardId":card,"receiptId":"structured-spec","expectedRevision":mapped["revision"],"expectedSpecDigest":adopted["card"]["spec"]["specDigest"],"expectedManifestDigest":source["adoptionCompatibility"]["specManifestDigest"]});
    assert!(
        call_unary(
            human,
            "decision-historical-blocked",
            "workflowBoard.confirmCliSpecMapping",
            confirm.clone()
        )
        .await
        .is_err()
    );
    assert!(call_unary(human,"decision-prerequisite-blocked","workflowBoard.exploreStep",json!({"cardId":card,"expectedRevision":mapped["revision"],"action":"step","continueRound":true,"answers":[{"decisionId":"D2","action":"edit","answer":"Native design"}]})).await.is_err());
    let first=call_unary(human,"decision-native-fact","workflowBoard.exploreStep",json!({"cardId":card,"expectedRevision":mapped["revision"],"action":"step","continueRound":true,"answers":[{"decisionId":"D1","action":"edit","answer":"Native fact confirmed"}]})).await?;
    let second=call_unary(human,"decision-native-design","workflowBoard.exploreStep",json!({"cardId":card,"expectedRevision":first["revision"],"action":"step","continueRound":true,"answers":[{"decisionId":"D2","action":"edit","answer":"Native design confirmed"}]})).await?;
    confirm["expectedRevision"] = second["revision"].clone();
    let confirmed = call_unary(
        human,
        "decision-spec-confirm",
        "workflowBoard.confirmCliSpecMapping",
        confirm.clone(),
    )
    .await?;
    assert_eq!(confirmed["recordedBy"], "product-reviewer");
    let approved=call_unary(human,"decision-spec-approve","workflowBoard.approveSpec",json!({"cardId":card,"expectedRevision":second["revision"],"expectedDigest":confirm["expectedSpecDigest"]})).await?;
    assert_eq!(approved["card"]["stage"], "plan");
    assert_eq!(
        approved["card"]["spec"]["preparationObligations"]["unresolvedDecisionIds"],
        json!(["D1", "D2"])
    );
    let rows = approved["card"]["cliImport"]["adoption"]["specObligations"]["obligations"]
        .as_array()
        .ok_or("source obligations")?;
    let assessment = rows
        .iter()
        .find(|row| row["key"] == "assessment")
        .ok_or("source assessment")?;
    assert_eq!(
        assessment["payload"]["unresolvedDecisions"],
        json!(["D1", "D2"])
    );
    approve_plan_with_pending_history(human, card, &approved, source).await?;
    Ok(())
}

pub(super) async fn approve_plan_with_pending_history(
    human: &mut WsTestClient,
    card: &Value,
    approved: &Value,
    source: &Value,
) -> TestResult {
    let authored = call_unary(
        human,
        "pending-plan-author",
        "workflowBoard.updatePlan",
        super::confirm::plan_request(card.as_str().ok_or("card")?, &approved["revision"]),
    )
    .await?;
    call_unary(human,"pending-plan-confirm","workflowBoard.confirmCliPlanMapping",json!({"projectId":"proj-product","cardId":card,"receiptId":"pending-plan","expectedRevision":authored["revision"],"expectedPlanDigest":authored["planDigest"],"expectedManifestDigest":source["adoptionCompatibility"]["planManifestDigest"],"specReceiptId":"structured-spec"})).await?;
    let plan=call_unary(human,"pending-plan-approve","workflowBoard.approvePlan",json!({"cardId":card,"expectedRevision":authored["revision"],"expectedPlanDigest":authored["planDigest"],"expectedSpecDigest":approved["specApproval"]["specDigest"]})).await?;
    assert_eq!(plan["card"]["stage"], "execute");
    assert_eq!(
        plan["card"]["spec"]["preparationObligations"]["unresolvedDecisionIds"],
        json!(["D1", "D2"])
    );
    Ok(())
}
