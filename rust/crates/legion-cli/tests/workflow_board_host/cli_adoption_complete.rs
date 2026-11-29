use super::{TestResult, WsTestClient, call_unary, confirm, source, start_product_host_fixture};
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    sqlite::SqliteStore,
};
use serde_json::{Value, json};

fn manual_source(root: &std::path::Path) -> TestResult {
    source::write(root)?;
    let path = root.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let mut value: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    value["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methodSelection":"explicit_method","methods":[{"id":"manual","kind":"manual","procedure":"Inspect current output.","expectedObservation":"Output matches."},{"id":"external","kind":"external","procedure":"Inspect current review.","expectedObservation":"Review confirms output."}]}]);
    std::fs::write(path, serde_json::to_vec(&value)?)?;
    Ok(())
}
fn authored_plan(card: &str, revision: &Value, preview: &Value) -> Value {
    let mut plan = confirm::plan_request(card, revision);
    let base = &preview["cliAdoptionReview"]["methodInputPlan"];
    for key in [
        "tasks",
        "checks",
        "acMappings",
        "strategy",
        "strategyMetadata",
        "strategyRationale",
        "granularity",
        "preparation",
    ] {
        if let Some(value) = base.get(key) {
            plan[key] = value.clone();
        }
    }
    plan["acceptanceMethodCatalog"] = json!([{"criterionId":"AC-01","methods":[
        {"id":"manual","kind":"manual","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"manual","acceptanceProcedure":{"id":"manual","procedure":"Inspect current output.","expectedObservation":{"kind":"observation","text":"Output matches."},"phase":"preDelivery","boundary":"real","fixtures":[]}}},
        {"id":"external","kind":"external","taskIds":["task"],"mapping":{"criterionId":"AC-01","method":"external","acceptanceProcedure":{"id":"external","procedure":"Inspect current review.","expectedObservation":{"kind":"observation","text":"Review confirms output."},"phase":"preDelivery","boundary":"real","fixtures":[]}}}
    ]}]);
    plan
}
async fn reject_unrelated_unsupported(
    human: &mut WsTestClient,
    root: &std::path::Path,
) -> TestResult {
    let path = root.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let original = std::fs::read(&path)?;
    let mut source: Value = serde_json::from_slice(&original)?;
    source["assurance"] = json!({"unmapped":"requires separate authority"});
    std::fs::write(&path, serde_json::to_vec(&source)?)?;
    let preview = call_unary(
        human,
        "unsupported-manual-preview",
        "workflowBoard.previewCliImport",
        json!({"projectId":"proj-product","specId":"spec-supported"}),
    )
    .await?;
    assert_eq!(preview["adoptionCompatibility"]["verdict"], "unsupported");
    let request = json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":preview["specManifest"][0]["preparationReview"]["nativePreparationProposal"]},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]});
    assert!(
        call_unary(
            human,
            "unsupported-manual-adopt",
            "workflowBoard.adoptAssessedCliDraft",
            request
        )
        .await
        .is_err()
    );
    std::fs::write(path, original)?;
    Ok(())
}
#[tokio::test]
async fn manual_method_completion_websocket_requires_exact_human_source_and_catalog() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    let root = temp.path().join("product-repo");
    manual_source(&root)?;
    reject_unrelated_unsupported(&mut human, &root).await?;
    let preview = call_unary(
        &mut human,
        "manual-preview",
        "workflowBoard.previewCliImport",
        json!({"projectId":"proj-product","specId":"spec-supported"}),
    )
    .await?;
    assert_eq!(
        preview["adoptionCompatibility"]["verdict"], "needsNativeInput",
        "{preview}"
    );
    let options = &preview["adoptionCompatibility"]["methodCatalogDraft"]["criteria"][0]["methods"];
    assert_eq!(options[0]["id"], "manual");
    assert_eq!(options[1]["id"], "external");
    assert!(options[0].get("phase").is_none());
    assert!(options[0].get("boundary").is_none());
    let adoption = json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":preview["specManifest"][0]["preparationReview"]["nativePreparationProposal"]},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]});
    let adopted = call_unary(
        &mut human,
        "manual-adopt",
        "workflowBoard.adoptAssessedCliDraft",
        adoption,
    )
    .await?;
    let card = adopted["cardId"].as_str().ok_or("card")?;
    let (input, plan) = author_manual_candidate(&mut human, &adopted, &preview).await?;
    let store = SqliteStore::open(&server.paths().db_path)?;
    let read = issue_scoped_session(
        store.connection(),
        IssueSessionInput::default()
            .with_subject("client:manual-read")
            .with_scopes(["orchestration:read"]),
    )?;
    let mut readonly = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", read.token),
    )
    .await?;
    confirm::reject_authority(
        &mut human,
        &mut agent,
        &mut readonly,
        "workflowBoard.completeCliMethodCatalog",
        &input,
    )
    .await?;
    confirm::reject_source_drift(
        &mut human,
        "workflowBoard.completeCliMethodCatalog",
        &input,
        &root,
    )
    .await?;
    let completed = call_unary(
        &mut human,
        "manual-complete",
        "workflowBoard.completeCliMethodCatalog",
        input.clone(),
    )
    .await?;
    assert_eq!(completed["recordedBy"], "product-reviewer");
    assert_eq!(completed["cardRevision"], plan["revision"]);
    assert!(completed.get("recordedSession").is_none());
    assert_eq!(
        call_unary(
            &mut human,
            "manual-replay",
            "workflowBoard.completeCliMethodCatalog",
            input.clone()
        )
        .await?,
        completed
    );
    assert_completed_review(&mut human, card, &input, &completed).await?;
    let mut stale = input;
    stale["expectedCatalogDigest"] = json!(format!("sha256:{}", "0".repeat(64)));
    assert!(
        call_unary(
            &mut human,
            "manual-stale",
            "workflowBoard.completeCliMethodCatalog",
            stale
        )
        .await
        .is_err()
    );
    server.shutdown().await?;
    Ok(())
}

async fn author_manual_candidate(
    human: &mut WsTestClient,
    adopted: &Value,
    preview: &Value,
) -> Result<(Value, Value), Box<dyn std::error::Error>> {
    let card = adopted["cardId"].as_str().ok_or("card")?;
    let spec = json!({"projectId":"proj-product","cardId":card,"receiptId":"manual-spec","expectedRevision":adopted["revision"],"expectedSpecDigest":adopted["card"]["spec"]["specDigest"],"expectedManifestDigest":preview["adoptionCompatibility"]["specManifestDigest"]});
    call_unary(
        human,
        "manual-spec",
        "workflowBoard.confirmCliSpecMapping",
        spec.clone(),
    )
    .await?;
    let approved = call_unary(human,"manual-spec-approve","workflowBoard.approveSpec",json!({"cardId":card,"expectedRevision":adopted["revision"],"expectedDigest":spec["expectedSpecDigest"]})).await?;
    let detail = call_unary(
        human,
        "manual-detail",
        "workflowBoard.getCard",
        json!({"cardId":card}),
    )
    .await?;
    let authored = authored_plan(card, &approved["revision"], &detail);
    let catalog: Vec<legion_contracts::workflow_board::AcceptanceMethodCatalogEntry> =
        serde_json::from_value(authored["acceptanceMethodCatalog"].clone())?;
    let plan = call_unary(human, "manual-plan", "workflowBoard.updatePlan", authored).await?;
    let input = json!({"projectId":"proj-product","cardId":card,"receiptId":"manual-completion","expectedRevision":plan["revision"],"expectedPlanDigest":plan["planDigest"],"expectedManifestDigest":preview["adoptionCompatibility"]["planManifestDigest"],"expectedCatalogDigest":legion_persistence::workflow_board_repo::method_catalog::digest(&catalog)?,"expectedHistoricalDigest":preview["adoptionCompatibility"]["methodCatalogDraft"]["historicalDigest"],"localMethods":[{"criterionId":"AC-01","methodId":"manual","phase":"preDelivery","boundary":"real","fixtures":[],"route":"manualHumanObservation"},{"criterionId":"AC-01","methodId":"external","phase":"preDelivery","boundary":"real","fixtures":[],"route":"externalHumanObservation"}]});
    Ok((input, plan))
}

async fn assert_completed_review(
    human: &mut WsTestClient,
    card: &str,
    input: &Value,
    completed: &Value,
) -> TestResult {
    let detail = call_unary(
        human,
        "manual-completed-detail",
        "workflowBoard.getCard",
        json!({"cardId":card}),
    )
    .await?;
    let review = &detail["cliAdoptionReview"]["methodCompletion"];
    assert_eq!(review["status"], "confirmed");
    assert_eq!(review["catalogDigest"], input["expectedCatalogDigest"]);
    assert_eq!(review["receipt"]["receiptId"], completed["receiptId"]);
    Ok(())
}
