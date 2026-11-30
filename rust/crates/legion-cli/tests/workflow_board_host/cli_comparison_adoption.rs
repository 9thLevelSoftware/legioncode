use super::{TestResult, WsTestClient, call_unary, start_product_host_fixture};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[tokio::test]
async fn distinct_source_design_comparisons_require_fresh_native_option_choices() -> TestResult {
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    write_source(&temp.path().join("product-repo"))?;
    super::assistance::write(&temp.path().join("product-repo"))?;
    super::assistance::reject_incomplete(&mut human, &temp.path().join("product-repo")).await?;
    reject_source_shapes(&mut human, &temp.path().join("product-repo")).await?;
    let preview = call_unary(
        &mut human,
        "comparison-source",
        "workflowBoard.previewCliImport",
        json!({"projectId":"proj-product","specId":"spec-supported"}),
    )
    .await?;
    super::assistance::assert_preview(&preview)?;
    let verdict = preview["adoptionCompatibility"]["verdict"].clone();
    assert_eq!(
        verdict, "supportedDraft",
        "{}",
        preview["adoptionCompatibility"]
    );
    let adopted=call_unary(&mut human,"comparison-adopt-source","workflowBoard.adoptAssessedCliDraft",json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":super::assistance::proposal(&preview)?},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]})).await?;
    super::assistance::assert_adopted(&adopted, &preview)?;
    let scope = json!({"projectId":"proj-product","cardId":adopted["cardId"]});
    let graph = call_unary(
        &mut human,
        "comparison-graph-preview",
        "workflowBoard.previewCliDecisionAdoption",
        scope.clone(),
    )
    .await?;
    assert_eq!(
        graph["comparisons"].as_array().ok_or("comparisons")?.len(),
        2
    );
    assert_eq!(graph["comparisons"][0]["recommendation"], "A");
    assert_eq!(graph["comparisons"][0]["selectedOptionId"], "B");
    assert!(graph["comparisonMappingDigest"].is_null());
    let mapped=call_unary(&mut human,"comparison-graph-adopt","workflowBoard.adoptCliDecisionGraph",json!({"projectId":"proj-product","cardId":adopted["cardId"],"expectedRevision":graph["cardRevision"],"expectedSpecManifestDigest":graph["specManifestDigest"],"expectedAdoptionDigest":graph["adoptionDigest"]})).await?;
    let mapped_preview = call_unary(
        &mut human,
        "comparison-mapped-preview",
        "workflowBoard.previewCliDecisionAdoption",
        scope.clone(),
    )
    .await?;
    assert!(mapped_preview["comparisonMappingDigest"].as_str().is_some());
    reject_selection_authority(
        &mut human,
        &server,
        &adopted,
        &mapped,
        &mapped_preview,
        &temp.path().join("product-repo"),
    )
    .await?;
    select_and_approve(
        &mut human,
        &mut agent,
        &adopted,
        &preview,
        &mapped,
        &mapped_preview,
    )
    .await?;
    super::comparison_portability::prove(&mut human, &server).await?;
    server.shutdown().await?;
    Ok(())
}

fn write_source(workspace: &Path) -> TestResult {
    super::decisions::write_source(workspace)?;
    let spec_path = workspace.join(".legion-cli/specs/spec-supported/SPEC.md");
    let mut spec = super::decisions::frontmatter(&fs::read_to_string(&spec_path)?)?;
    spec["decisions"][0]["planning"]["kind"] = json!("design");
    let prep_path = workspace.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let mut prep: Value = serde_json::from_slice(&fs::read(&prep_path)?)?;
    prep["comparisons"] = json!([comparison("C1", "D1"), comparison("C2", "D2")]);
    fs::write(prep_path, serde_json::to_vec(&prep)?)?;
    fs::write(&spec_path, format!("---\n{spec}\n---\nContext.\n"))?;
    fs::write(
        workspace.join(".legion-cli/discuss/DISCUSS.md"),
        format!(
            "---\n{}\n---\n",
            json!({"schemaVersion":"legion-cli-discuss/v1","decisions":spec["decisions"]})
        ),
    )?;
    Ok(())
}

fn comparison(id: &str, decision: &str) -> Value {
    let alternative = |id: &str| json!({"id":id,"name":id,"behavior":"Local behavior","constraints":["Local only"],"failureImplications":["Return error"],"testingApproach":"Native check","tradeoffs":["Explicit boundary"]});
    json!({"id":id,"decisionId":decision,"stageId":"functional-design","alternatives":[alternative("A"),alternative("B")],"recommendation":"A","selectedOptionId":"B","rationale":"Historical human selected B","revisionCount":1})
}

async fn reject_source_shapes(human: &mut WsTestClient, workspace: &Path) -> TestResult {
    let path = workspace.join(".legion-cli/workflow/spec-supported/preparation.yaml");
    let bytes = fs::read(&path)?;
    for scenario in 0..4 {
        let mut source: Value = serde_json::from_slice(&bytes)?;
        match scenario {
            0 => source["comparisons"][1]["decisionId"] = json!("D1"),
            1 => source["comparisons"][0]["revisionCount"] = json!(2),
            2 => source["comparisons"][0]["selectedOptionId"] = json!("UNKNOWN"),
            _ => source["comparisons"][0]["extraMeaning"] = json!(true),
        }
        fs::write(&path, serde_json::to_vec(&source)?)?;
        let preview = call_unary(
            human,
            "comparison-unsupported",
            "workflowBoard.previewCliImport",
            json!({"projectId":"proj-product","specId":"spec-supported"}),
        )
        .await?;
        assert_eq!(preview["adoptionCompatibility"]["verdict"], "unsupported");
        assert!(call_unary(human,"comparison-no-partial-adoption","workflowBoard.adoptAssessedCliDraft",json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":super::assistance::proposal(&preview)?},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]})).await.is_err());
    }
    fs::write(path, bytes)?;
    Ok(())
}

async fn reject_selection_authority(
    human: &mut WsTestClient,
    server: &legion_cli::serve::RunningServer,
    adopted: &Value,
    mapped: &Value,
    preview: &Value,
    workspace: &Path,
) -> TestResult {
    use legion_persistence::{
        auth_mutations::{IssueSessionInput, issue_scoped_session, revoke_session},
        sqlite::SqliteStore,
    };
    let store = SqliteStore::open(&server.paths().db_path)?;
    let input = json!({"projectId":"proj-product","cardId":adopted["cardId"],"comparisonId":"C1","optionId":"A","rationale":"Current human choice","expectedRevision":mapped["revision"],"expectedMappingDigest":preview["comparisonMappingDigest"]});
    for scope in ["orchestration:read", "orchestration:operate"] {
        let issued = issue_scoped_session(
            store.connection(),
            IssueSessionInput::default()
                .with_subject("client:comparison-negative")
                .with_scopes([scope]),
        )?;
        let mut client = WsTestClient::connect(
            server.addr(),
            &format!("/ws?orchestrationProtocol=2&wsTicket={}", issued.token),
        )
        .await?;
        if scope == "orchestration:operate" {
            assert!(revoke_session(store.connection(), &issued.session_id)?);
        }
        assert!(
            call_unary(
                &mut client,
                "comparison-scope-denied",
                "workflowBoard.selectCliComparisonOption",
                input.clone()
            )
            .await
            .is_err()
        );
    }
    let path = workspace.join(".legion-cli/tasks/task.md");
    let original = fs::read(&path)?;
    fs::write(&path, b"Changed exact original task source")?;
    let rejected = call_unary(
        human,
        "comparison-source-drift",
        "workflowBoard.selectCliComparisonOption",
        input,
    )
    .await;
    fs::write(path, original)?;
    assert!(rejected.is_err());
    let count: i64 = store.connection().query_row(
        "SELECT COUNT(*) FROM workflow_board_cli_comparison_selections",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}

async fn select_and_approve(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    adopted: &Value,
    source: &Value,
    mapped: &Value,
    preview: &Value,
) -> TestResult {
    let card = &adopted["cardId"];
    let mut confirm = json!({"projectId":"proj-product","cardId":card,"receiptId":"structured-spec","expectedRevision":mapped["revision"],"expectedSpecDigest":adopted["card"]["spec"]["specDigest"],"expectedManifestDigest":source["adoptionCompatibility"]["specManifestDigest"]});
    assert!(
        call_unary(
            human,
            "comparison-no-choice",
            "workflowBoard.confirmCliSpecMapping",
            confirm.clone()
        )
        .await
        .is_err()
    );
    let mut choice = json!({"projectId":"proj-product","cardId":card,"comparisonId":"C1","optionId":"A","rationale":"Current human independently selected A","expectedRevision":mapped["revision"],"expectedMappingDigest":preview["comparisonMappingDigest"]});
    reject_choice_input(human, agent, &choice).await?;
    let first = call_unary(
        human,
        "comparison-first-choice",
        "workflowBoard.selectCliComparisonOption",
        choice.clone(),
    )
    .await?;
    confirm["expectedRevision"] = first["revision"].clone();
    assert!(
        call_unary(
            human,
            "comparison-sibling-missing",
            "workflowBoard.confirmCliSpecMapping",
            confirm.clone()
        )
        .await
        .is_err()
    );
    let one = call_unary(
        human,
        "comparison-partial-preview",
        "workflowBoard.previewCliDecisionAdoption",
        json!({"projectId":"proj-product","cardId":card}),
    )
    .await?;
    assert_eq!(
        one["comparisonSelections"]
            .as_array()
            .ok_or("selections")?
            .len(),
        1
    );
    choice["comparisonId"] = json!("C2");
    choice["expectedRevision"] = first["revision"].clone();
    let second = call_unary(
        human,
        "comparison-second-choice",
        "workflowBoard.selectCliComparisonOption",
        choice.clone(),
    )
    .await?;
    let complete = call_unary(
        human,
        "comparison-complete-preview",
        "workflowBoard.previewCliDecisionAdoption",
        json!({"projectId":"proj-product","cardId":card}),
    )
    .await?;
    assert_eq!(
        complete["comparisonSelections"]
            .as_array()
            .ok_or("selections")?
            .len(),
        2
    );
    assert_eq!(complete["comparisonSelections"][0]["optionId"], "A");
    assert_eq!(complete["comparisons"][0]["selectedOptionId"], "B");
    assert_eq!(complete["comparisons"][0]["recommendation"], "A");
    finish_approval(human, card, &second, &mut confirm, source).await
}

async fn finish_approval(
    human: &mut WsTestClient,
    card: &Value,
    second: &Value,
    confirm: &mut Value,
    source: &Value,
) -> TestResult {
    let edited=call_unary(human,"comparison-untyped-edit","workflowBoard.exploreStep",json!({"cardId":card,"expectedRevision":second["revision"],"action":"step","continueRound":true,"answers":[{"decisionId":"D2","action":"edit","answer":"Ordinary free text cannot stand in for exact selection"}]})).await?;
    confirm["expectedRevision"] = edited["revision"].clone();
    assert!(
        call_unary(
            human,
            "comparison-stale-choice",
            "workflowBoard.confirmCliSpecMapping",
            confirm.clone()
        )
        .await
        .is_err()
    );
    let current = call_unary(
        human,
        "comparison-current-preview",
        "workflowBoard.previewCliDecisionAdoption",
        json!({"projectId":"proj-product","cardId":card}),
    )
    .await?;
    let restored=call_unary(human,"comparison-new-native-choice","workflowBoard.selectCliComparisonOption",json!({"projectId":"proj-product","cardId":card,"comparisonId":"C2","optionId":"A","rationale":"Fresh current choice after edit","expectedRevision":edited["revision"],"expectedMappingDigest":current["comparisonMappingDigest"]})).await?;
    confirm["expectedRevision"] = restored["revision"].clone();
    call_unary(
        human,
        "comparison-confirm-spec",
        "workflowBoard.confirmCliSpecMapping",
        confirm.clone(),
    )
    .await?;
    let approved=call_unary(human,"comparison-approve-spec","workflowBoard.approveSpec",json!({"cardId":card,"expectedRevision":restored["revision"],"expectedDigest":confirm["expectedSpecDigest"]})).await?;
    assert_eq!(approved["card"]["stage"], "plan");
    super::decisions::approve_plan_with_pending_history(human, card, &approved, source).await
}

async fn reject_choice_input(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    choice: &Value,
) -> TestResult {
    assert!(
        call_unary(
            agent,
            "comparison-agent",
            "workflowBoard.selectCliComparisonOption",
            choice.clone()
        )
        .await
        .is_err()
    );
    for (field, bad) in [
        ("projectId", json!("other-project")),
        ("expectedMappingDigest", json!("sha256:stale")),
        ("optionId", json!("UNKNOWN")),
        ("recordedBy", json!("forged")),
    ] {
        let mut rejected = choice.clone();
        rejected[field] = bad;
        assert!(
            call_unary(
                human,
                "comparison-invalid-choice",
                "workflowBoard.selectCliComparisonOption",
                rejected
            )
            .await
            .is_err()
        );
    }
    Ok(())
}
