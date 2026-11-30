#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use serde_json::Value;
use serde_json::json;
use std::path::Path;
use support::{TestResult, setup_m2_board};

#[tokio::test]
async fn explicitly_incomplete_native_preparation_blocks_spec_approval() -> TestResult {
    let (_temp, _orchestrator, board, _root) = setup_m2_board()?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Native preparation","modelSelection":support::replay_model()}))?)?;
    let updated=board.update_spec(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"brief":"Preserve explicit preparation obligations","acceptanceCriteria":[{"id":"AC-1","text":"The intended behavior works"}],"preparationObligations":{"schemaVersion":"legioncode-preparation/v1","stageDecisions":[],"specArtifacts":[],"unresolvedDecisionIds":[]}}))?).await?;
    let result = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":updated.revision}),
            )?,
            "human",
        )
        .await;
    assert!(
        result.is_err(),
        "Explicit unassessed preparation must not disappear or approve as legacy work"
    );
    Ok(())
}

fn artifact(
    root: &Path,
    id: &str,
    stage: &str,
    fields: Value,
    inputs: Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let path = format!("prep/{id}.md");
    std::fs::create_dir_all(root.join("prep"))?;
    let bytes = format!("Exact native preparation fixture {id}\n");
    std::fs::write(root.join(&path), &bytes)?;
    let mut artifact = json!({"id":id,"version":1,"stage":stage,"path":path,"digest":legion_workflows::sha256_prefixed(bytes.as_bytes())});
    let object = artifact.as_object_mut().ok_or("artifact object")?;
    object.insert("inputs".into(), inputs);
    object.insert("fields".into(), fields);
    Ok(artifact)
}
fn model(root: &Path, architecture: bool) -> Result<Value, Box<dyn std::error::Error>> {
    let context = artifact(
        root,
        "context",
        "context",
        json!({"goal":"Scoped behavior","affectedPaths":"src/feature.ts","constraints":"Preserve sessions","assumptions":"Isolated native fixture"}),
        json!([]),
    )?;
    let requirements = artifact(
        root,
        "requirements",
        "requirements",
        json!({"outcomes":"Scoped behavior works","invariants":"Sessions survive","acceptanceIds":"AC-1","qualityAttributes":"Observable acceptance"}),
        json!([]),
    )?;
    let stages = [
        "context",
        "requirements",
        "user-experience",
        "functional-design",
        "architecture",
        "nfr-design",
        "infrastructure-design",
        "delivery-handoff",
    ];
    Ok(
        json!({"schemaVersion":"legioncode-preparation/v1","stageDecisions":stages.map(|stage|json!({"stage":stage,"decision":if ["context","requirements"].contains(&stage)||(architecture&&stage=="architecture"){"required"}else{"notApplicable"},"rationale":"Explicit bounded native fixture scope","evidenceRefs":["assumption: isolated native approval fixture"]})),"specArtifacts":[context,requirements],"unresolvedDecisionIds":[]}),
    )
}
fn plan_input(id: &legion_contracts::ids::WorkflowCardId, revision: u64) -> Value {
    json!({"cardId":id,"expectedRevision":revision,"lenses":[{"lens":"ux","applicable":false,"reason":"Backend fixture"},{"lens":"functional","applicable":true,"summary":"Observable behavior"},{"lens":"architecture","applicable":true,"summary":"Bounded module"},{"lens":"quality","applicable":true,"summary":"Native fixture"},{"lens":"infrastructure","applicable":false,"reason":"Local fixture"},{"lens":"delivery","applicable":true,"summary":"Local handoff"}],"alternatives":[{"id":"direct","title":"Direct","summary":"Small local change","tradeoffs":"Narrow reuse"},{"id":"layered","title":"Layered","summary":"Separate adapter","tradeoffs":"More surface"}],"selectedAlternativeId":"direct","selectionRationale":"Smallest bounded implementation","strategy":"outcomes","granularity":"balanced","tasks":[{"taskId":"TSK-1","title":"Implement scoped behavior","filesAllowed":["src/feature.ts"],"testingMethod":"existing-checks"}],"acMappings":[{"criterionId":"AC-1","method":"manual","procedure":"Inspect observable behavior"}]})
}

#[tokio::test]
async fn preparation_roundtrip_omission_freshness_and_authenticated_approval_remain_strict()
-> TestResult {
    let (_temp, _orchestrator, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let model = model(root, false)?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Current native preparation","modelSelection":support::replay_model()}))?)?;
    let updated=board.update_spec(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"brief":"Preserve declared native preparation","acceptanceCriteria":[{"id":"AC-1","text":"The intended behavior works"}],"preparationObligations":model}))?).await?;
    assert_eq!(
        serde_json::to_value(&updated.card)?["spec"]["preparationObligations"],
        model
    );
    let denied = board
        .approve_spec_authenticated(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":updated.revision}),
            )?,
            "unknown-human",
            "revoked-session",
        )
        .await
        .expect_err("Preparation cannot replace current human authority");
    assert!(denied.message.contains("session"));
    let approved = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":updated.revision}),
            )?,
            "human",
        )
        .await?;
    let legacy=board.update_spec(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":approved.revision,"brief":"Unrelated native wording edit"}))?).await?;
    assert_eq!(
        serde_json::to_value(&legacy.card)?["spec"]["preparationObligations"],
        model
    );
    std::fs::write(root.join("prep/context.md"), "Changed source basis")?;
    let blocked = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":legacy.revision}),
            )?,
            "human",
        )
        .await
        .expect_err("Stale current artifact must block");
    assert!(blocked.message.contains("stale_input"));
    assert!(blocked.message.contains("prep/context.md"));
    assert!(serde_json::from_value::<legion_contracts::workflow_board::WorkflowBoardUpdateSpecInput>(json!({"cardId":updated.card_id,"expectedRevision":legacy.revision,"preparationObligations":null})).is_err());
    let mut changed = model.clone();
    changed["specArtifacts"][0]["fields"]["goal"] = json!("Changed goal under same version");
    assert!(board.update_spec(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":legacy.revision,"preparationObligations":changed}))?).await.is_err());
    Ok(())
}

#[tokio::test]
async fn plan_preparation_cannot_replace_accepted_spec_and_binds_its_own_digest() -> TestResult {
    let (_temp, _orchestrator, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let model = model(root, true)?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Staged preparation","modelSelection":support::replay_model()}))?)?;
    let updated=board.update_spec(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"brief":"Prepare governing intent before downstream design","acceptanceCriteria":[{"id":"AC-1","text":"The intended behavior works"}],"preparationObligations":model}))?).await?;
    let spec = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":updated.revision}),
            )?,
            "human",
        )
        .await?;
    let plan = board
        .update_plan(&serde_json::from_value(plan_input(
            &updated.card_id,
            spec.revision,
        ))?)
        .await?;
    let missing = board
        .approve_plan(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":plan.revision}),
            )?,
            "human",
        )
        .await
        .expect_err("Required downstream area stays missing");
    assert!(missing.message.contains("missing_artifact"));
    let inputs=model["specArtifacts"].as_array().ok_or("Spec artifacts")?.iter().map(|p|json!({"path":p["path"],"digest":p["digest"],"producer":{"artifactId":p["id"],"version":p["version"]}})).collect::<Vec<_>>();
    let design = artifact(
        root,
        "architecture",
        "architecture",
        json!({"decision":"Keep source ownership local","interfaces":"One function","failureCompatibility":"Preserve existing sessions","verification":"Check observed behavior"}),
        json!(inputs),
    )?;
    let ready=board.update_plan(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":plan.revision,"preparationArtifacts":[design]}))?).await?;
    assert_ne!(ready.plan_digest, plan.plan_digest);
    assert_eq!(
        ready.spec_approval.as_ref().map(|a| a.status),
        spec.card.spec_approval.as_ref().map(|a| a.status)
    );
    let omitted=board.update_plan(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":ready.revision,"selectionRationale":"Same approved intent and exact design basis"}))?).await?;
    assert_eq!(
        serde_json::to_value(&omitted.card)?["plan"]["preparationArtifacts"],
        json!([design])
    );
    let approved = board
        .approve_plan(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":omitted.revision}),
            )?,
            "human",
        )
        .await?;
    std::fs::write(
        root.join("prep/requirements.md"),
        "Changed governing requirements",
    )?;
    let launch = board
        .start_stage(&serde_json::from_value(json!({
            "cardId": updated.card_id,
            "expectedRevision": approved.revision,
            "stage": "execute",
            "runtimeMode": "full-access",
            "interactionMode": "default"
        }))?)
        .await
        .expect_err("Execute must revalidate approved preparation inputs");
    assert!(launch.message.contains("prep/requirements.md"), "{launch}");
    let changed=board.update_plan(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":approved.revision,"selectionRationale":"Review same draft after source changed"}))?).await?;
    let stale = board
        .approve_plan(
            &serde_json::from_value(
                json!({"cardId":updated.card_id,"expectedRevision":changed.revision}),
            )?,
            "human",
        )
        .await
        .expect_err("Plan cannot bypass changed governing artifact");
    assert!(stale.message.contains("prep/requirements.md"));
    assert!(serde_json::from_value::<legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput>(json!({"cardId":updated.card_id,"expectedRevision":changed.revision,"preparationArtifacts":null})).is_err());
    Ok(())
}

#[tokio::test]
async fn new_worktree_checks_materialized_preparation_before_provider_dispatch() -> TestResult {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let model = model(Path::new(&root), false)?;
    let created = board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Materialized preparation","modelSelection":support::replay_model()}))?)?;
    let spec = board.update_spec(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"brief":"Bound materialized inputs","acceptanceCriteria":[{"id":"AC-1","text":"Behavior works"}],"preparationObligations":model}))?).await?;
    let approved = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":spec.card_id,"expectedRevision":spec.revision}),
            )?,
            "human",
        )
        .await?;
    let plan = board
        .update_plan(&serde_json::from_value(plan_input(
            &spec.card_id,
            approved.revision,
        ))?)
        .await?;
    let approved = board
        .approve_plan(
            &serde_json::from_value(
                json!({"cardId":spec.card_id,"expectedRevision":plan.revision}),
            )?,
            "human",
        )
        .await?;
    let result = board.start_stage(&serde_json::from_value(json!({"cardId":spec.card_id,"expectedRevision":approved.revision,"stage":"execute","runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"worktree","baseRef":"HEAD"}}))?).await;
    let error = result
        .expect_err("Uncommitted preparation absent from the created worktree must block dispatch");
    assert!(error.message.contains("prep/context.md"), "{error}");
    let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'",[],|row|row.get::<_,u64>(0))?,0);
    Ok(())
}

#[tokio::test]
async fn unsupported_persisted_preparation_cannot_be_erased_by_an_older_client_edit() -> TestResult
{
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let model = model(Path::new(&root), false)?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Unknown preparation","modelSelection":support::replay_model()}))?)?;
    let updated=board.update_spec(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"acceptanceCriteria":[{"id":"AC-1","text":"Behavior works"}],"preparationObligations":model}))?).await?;
    {
        let conn = orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        conn.execute("UPDATE workflow_board_cards SET spec_json=json_set(spec_json,'$.preparationObligations.schemaVersion','unsupported-future') WHERE card_id=?1",[updated.card_id.as_str()])?;
    }
    let result=board.update_spec(&serde_json::from_value(json!({"cardId":updated.card_id,"expectedRevision":updated.revision,"brief":"Older client omission","acceptanceCriteria":[{"id":"AC-1","text":"Behavior works"}]}))?).await;
    assert!(
        result.is_err(),
        "Unknown persisted obligations must remain visible and blocking rather than default to legacy fields"
    );
    Ok(())
}
