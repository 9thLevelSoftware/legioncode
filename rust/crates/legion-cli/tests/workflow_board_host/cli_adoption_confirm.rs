use super::{TestResult, WsTestClient, call_unary};
use serde_json::{Value, json};

pub(super) async fn prove(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    readonly: &mut WsTestClient,
    adopted: &Value,
    preview: &Value,
    conn: &rusqlite::Connection,
    workspace: &std::path::Path,
) -> TestResult {
    let card = adopted["cardId"].as_str().ok_or("card")?;
    let spec = json!({"projectId":"proj-product","cardId":card,"receiptId":"ws-spec-confirm","expectedRevision":adopted["revision"],"expectedSpecDigest":adopted["card"]["spec"]["specDigest"],"expectedManifestDigest":preview["adoptionCompatibility"]["specManifestDigest"]});
    reject_authority(
        human,
        agent,
        readonly,
        "workflowBoard.confirmCliSpecMapping",
        &spec,
    )
    .await?;
    reject_source_drift(
        human,
        "workflowBoard.confirmCliSpecMapping",
        &spec,
        workspace,
    )
    .await?;
    let confirmed = call_unary(
        human,
        "spec-confirm",
        "workflowBoard.confirmCliSpecMapping",
        spec.clone(),
    )
    .await?;
    assert_eq!(confirmed["phase"], "spec");
    assert_eq!(confirmed["recordedBy"], "product-reviewer");
    assert!(confirmed.get("recordedBySession").is_none());
    assert_refresh(conn, card, &spec, &confirmed)?;
    assert_eq!(
        call_unary(
            human,
            "spec-replay",
            "workflowBoard.confirmCliSpecMapping",
            spec.clone()
        )
        .await?,
        confirmed
    );
    assert_refresh(conn, card, &spec, &confirmed)?;
    reject_changed_replay(human, "workflowBoard.confirmCliSpecMapping", &spec).await?;
    let approved=call_unary(human,"mapped-spec-approve","workflowBoard.approveSpec",json!({"cardId":card,"expectedRevision":adopted["revision"],"expectedDigest":spec["expectedSpecDigest"]})).await?;
    let plan = call_unary(
        human,
        "mapped-plan-author",
        "workflowBoard.updatePlan",
        plan_request(card, &approved["revision"]),
    )
    .await?;
    let request = json!({"projectId":"proj-product","cardId":card,"receiptId":"ws-plan-confirm","expectedRevision":plan["revision"],"expectedPlanDigest":plan["planDigest"],"expectedManifestDigest":preview["adoptionCompatibility"]["planManifestDigest"],"specReceiptId":confirmed["receiptId"]});
    reject_authority(
        human,
        agent,
        readonly,
        "workflowBoard.confirmCliPlanMapping",
        &request,
    )
    .await?;
    reject_source_drift(
        human,
        "workflowBoard.confirmCliPlanMapping",
        &request,
        workspace,
    )
    .await?;
    let confirmed = call_unary(
        human,
        "plan-confirm",
        "workflowBoard.confirmCliPlanMapping",
        request.clone(),
    )
    .await?;
    assert_eq!(confirmed["phase"], "plan");
    assert_eq!(confirmed["recordedBy"], "product-reviewer");
    assert_refresh(conn, card, &request, &confirmed)?;
    assert_eq!(
        call_unary(
            human,
            "plan-replay",
            "workflowBoard.confirmCliPlanMapping",
            request.clone()
        )
        .await?,
        confirmed
    );
    assert_refresh(conn, card, &request, &confirmed)?;
    reject_changed_replay(human, "workflowBoard.confirmCliPlanMapping", &request).await?;
    let approved=call_unary(human,"mapped-plan-approve","workflowBoard.approvePlan",json!({"cardId":card,"expectedRevision":plan["revision"],"expectedSpecDigest":spec["expectedSpecDigest"],"expectedPlanDigest":plan["planDigest"]})).await?;
    assert_eq!(approved["card"]["stage"], "execute");
    Ok(())
}

pub(super) async fn reject_source_drift(
    human: &mut WsTestClient,
    method: &str,
    input: &Value,
    workspace: &std::path::Path,
) -> TestResult {
    let path = workspace.join(".legion-cli/tasks/task.md");
    let original = std::fs::read_to_string(&path)?;
    std::fs::write(
        &path,
        format!("{original}\nSource changed after adoption.\n"),
    )?;
    let rejected = call_unary(human, "mapping-source-drift", method, input.clone())
        .await
        .expect_err("Exact adopted source bytes are required");
    assert!(rejected.to_string().contains("source"), "{rejected}");
    std::fs::write(path, original)?;
    Ok(())
}

fn assert_refresh(
    conn: &rusqlite::Connection,
    card: &str,
    input: &Value,
    result: &Value,
) -> TestResult {
    let (revision, updated): (i64, String) = conn.query_row(
        "SELECT revision,updated_at FROM workflow_board_cards WHERE card_id=?1",
        [card],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(json!(revision), input["expectedRevision"]);
    assert_eq!(json!(updated), result["recordedAt"]);
    Ok(())
}

pub(super) async fn reject_authority(
    human: &mut WsTestClient,
    agent: &mut WsTestClient,
    readonly: &mut WsTestClient,
    method: &str,
    input: &Value,
) -> TestResult {
    let denied = call_unary(agent, "mapping-agent", method, input.clone())
        .await
        .expect_err("Agent cannot confirm mapping");
    assert!(
        denied.to_string().contains("client:interactive"),
        "{denied}"
    );
    let denied = call_unary(readonly, "mapping-read", method, input.clone())
        .await
        .expect_err("Operate scope required");
    assert!(
        denied.to_string().contains("orchestration:operate"),
        "{denied}"
    );
    let mut cross = input.clone();
    cross["projectId"] = json!("proj-restored");
    let denied = call_unary(human, "mapping-project", method, cross)
        .await
        .expect_err("Card must belong to requested project");
    assert!(denied.to_string().contains("another project"), "{denied}");
    let mut forged = input.clone();
    forged["actor"] = json!("forged-owner");
    assert!(
        call_unary(human, "mapping-forged-wire-actor", method, forged)
            .await
            .is_err()
    );
    Ok(())
}

async fn reject_changed_replay(
    human: &mut WsTestClient,
    method: &str,
    input: &Value,
) -> TestResult {
    let mut changed = input.clone();
    changed["expectedManifestDigest"] = json!(format!("sha256:{}", "0".repeat(64)));
    assert!(
        call_unary(human, "mapping-changed-replay", method, changed)
            .await
            .is_err()
    );
    Ok(())
}

pub(super) fn plan_request(card: &str, revision: &Value) -> Value {
    json!({"cardId":card,"expectedRevision":revision,"lenses":(["ux","functional","architecture","quality","infrastructure","delivery"].map(|lens|json!({"lens":lens,"applicable":false,"reason":"Exact local scope"}))),"alternatives":[{"id":"local","title":"Local","summary":"Keep current interface","tradeoffs":"Local only"},{"id":"expanded","title":"Expanded","summary":"Expand interface","tradeoffs":"More scope"}],"selectedAlternativeId":"local","selectionRationale":"Keep exact local scope","strategy":"outcomes","strategyRationale":"Preserve local behavior","granularity":"balanced","strategyMetadata":{"outcomes":[{"id":"outcome","statement":"Preserve local output","criterionIds":["AC-01"],"taskIds":["task"]}]},"tasks":[{"taskId":"task","title":"Local task","blockedBy":[],"blocks":[],"filesAllowed":["src/input.rs"],"filesForbidden":[],"expectedArtifacts":[],"verificationCommands":[["git","diff","--exit-code"]],"testingMethod":"existing-checks","testingIntent":{"behavior":"Preserve local output","testInterface":"git diff --exit-code"}}],"checks":[{"id":"check","criterionId":"AC-01","ownerTaskId":"task","argv":["git","diff","--exit-code"],"description":"exit code 0"}],"acMappings":[{"criterionId":"AC-01","method":"automated","checkIds":["check"]}]})
}
