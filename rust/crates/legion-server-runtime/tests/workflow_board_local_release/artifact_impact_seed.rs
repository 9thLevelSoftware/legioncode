use super::{ACTOR, PROJECT, TestResult, accept_target, setup_m2_board};
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{ProductDesignCommandInput, ProductDesignSnapshot};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, io::Write as _, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn content() -> Value {
    let areas:Vec<_>=["product","ux","domain","architecture","interfaces","quality","operations"].into_iter().map(|area|json!({"area":area,"disposition":"required","rationale":"Review the local operator, entrypoint and inspection boundaries","sourceRefs":["Accepted local package intent"],"artifactIds":["ownership","api","screen","unrelated"]})).collect();
    let artifact = |id: &str,
                    title: &str,
                    text: &str,
                    requirements: &[&str],
                    dependencies: &[&str]| json!({"id":id,"title":title,"kind":"document","content":text,"requirementIds":requirements,"sourceRefs":["Human-authored local package design"],"dependsOnArtifactIds":dependencies});
    json!({"title":"Local package ownership and operator controls","areas":areas,"artifacts":[
        artifact("ownership","Operator ownership contract","The local operator owns the destination and explicitly authorizes installation. An inspection never grants permission to replace installed bytes.",&["payload"],&[]),
        artifact("api","Package command boundary","The entrypoint emits readiness and status only under the accepted operator ownership contract. The command boundary must preserve the exact requested operation.",&["status"],&["ownership"]),
        artifact("screen","Operator inspection screen","Show command identity and observed status using the declared command boundary. Inspection and explicit installation are separate user actions.",&[],&["api"]),
        artifact("unrelated","Local support glossary","The support glossary explains readiness versus status terminology. It declares no dependency on the ownership contract.",&[],&[])
    ]})
}

fn apply(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    command: &str,
    action: &Value,
) -> Result<ProductDesignSnapshot> {
    let input: ProductDesignCommandInput = serde_json::from_value(
        json!({"projectId":PROJECT,"commandId":command,"expectedRevision":board.get_design(&ProjectId::new(PROJECT)?)?.revision,"expectedBaselineId":baseline,"action":action}),
    )?;
    Ok(board.apply_design_command(ACTOR, session, &input)?)
}

fn accept_design(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
) -> Result<ProductDesignSnapshot> {
    let saved = apply(
        board,
        session,
        baseline,
        "artifact-origin-save",
        &json!({"type":"saveDraft","content":content()}),
    )?;
    let draft = saved.draft.ok_or("initial Design")?;
    let submitted = apply(
        board,
        session,
        baseline,
        "artifact-origin-submit",
        &json!({"type":"submitDraft","designId":draft.design_id}),
    )?;
    apply(
        board,
        session,
        baseline,
        "artifact-origin-review",
        &json!({"type":"recordReview","designId":draft.design_id,"digest":draft.digest,"expectedDownstreamImpactDigest":submitted.downstream_impact.and_then(|impact|impact.digest),"review":{"scope":"Declared ownership, command, screen and glossary contracts","procedure":"Read exact requirement links and the declared dependency graph","findings":[],"limitations":"Controlled fixture human review; no implemented behavior, provider judgment or runtime evidence is claimed"}}),
    )?;
    apply(
        board,
        session,
        baseline,
        "artifact-origin-accept",
        &json!({"type":"acceptDesign","designId":draft.design_id,"digest":draft.digest}),
    )
}

fn linked_card(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
) -> Result<Value> {
    let card=board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":"Inspect revised operator contract","brief":"Idle planned work linked to the local package capability. No implementation or provider work has begun.","sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"direct","wireframesEnabled":false,"workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access"}))?)?;
    let current = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":"artifact-link-card","expectedRevision":current.revision,"expectedBaselineId":baseline,"action":{"type":"linkCard","cardId":card.summary.card_id,"capabilityIds":["local-app"]}}))?)?;
    Ok(
        json!({"cardId":card.summary.card_id,"revision":card.summary.revision,"stage":card.summary.stage}),
    )
}

#[tokio::test]
async fn artifact_impact_client_fixture_preserves_exact_declared_graph() -> TestResult {
    let (temp, orchestrator, board, workspace) = setup_m2_board()?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    let baseline = accept_target(&board, &session)?;
    let accepted = accept_design(&board, &session, &baseline)?
        .accepted
        .ok_or("accepted Design")?;
    let card = linked_card(&board, &session, &baseline)?;
    let mut proposed = accepted.content.clone();
    proposed.artifacts.iter_mut().find(|artifact|artifact.id=="ownership").ok_or("ownership")?.content.push_str(" Revised obligation: before replacement, the operator must independently inspect the current destination identity and explicitly confirm its authority.");
    let draft = apply(
        &board,
        &session,
        &baseline,
        "artifact-replacement-save",
        &json!({"type":"saveDraft","content":proposed}),
    )?
    .draft
    .ok_or("replacement")?;
    let submitted = apply(
        &board,
        &session,
        &baseline,
        "artifact-replacement-submit",
        &json!({"type":"submitDraft","designId":draft.design_id}),
    )?;
    assert!(
        submitted
            .draft
            .as_ref()
            .ok_or("submitted Design")?
            .review
            .is_none()
    );
    let view = serde_json::to_value(&submitted)?;
    assert_eq!(
        view["downstreamImpact"]["artifactImpact"],
        json!({
            "changes":[{"artifactId":"ownership","change":"modified"}],
            "affectedArtifactIds":["api","screen"],
            "affectedRequirementIds":["payload","status"],
            "nonArtifactContentChanged":false,"complete":true,"diagnostic":null,
        })
    );
    assert_eq!(accepted.content.artifacts.len(), 4);
    assert_eq!(
        submitted
            .downstream_impact
            .as_ref()
            .ok_or("work impact")?
            .affected_work
            .len(),
        1
    );
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        assert!(legion_persistence::auth_mutations::revoke_session(
            &conn, &session
        )?);
    }
    let record = json!({"home":temp.path(),"workspace":workspace,"projectId":PROJECT,"baselineId":baseline,
        "acceptedDesignId":accepted.design_id,"acceptedDesignDigest":accepted.digest,
        "replacementDesignId":draft.design_id,"replacementDesignDigest":draft.digest,
        "designRevision":submitted.revision,"linkedIdleCard":card,
        "expected":{"changedArtifactIds":["ownership"],"dependentArtifactIds":["api","screen"],"noDeclaredDependencyArtifactIds":["unrelated"],"affectedRequirementIds":["payload","status"],"providerStarts":0,"stageRuns":0},
        "designSnapshot":submitted,"fixtureSessionRevoked":true});
    if write_manifest(&record)? {
        let _ = temp.keep();
    }
    Ok(())
}

fn write_manifest(record: &Value) -> Result<bool> {
    let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_ARTIFACT_IMPACT_FIXTURE_MANIFEST")
    else {
        return Ok(false);
    };
    let path = Path::new(&manifest);
    if !path.is_absolute() || path.exists() {
        return Err("Expected a new absolute artifact impact fixture manifest".into());
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    eprintln!(
        "ARTIFACT_IMPACT_CLIENT_FIXTURE retained exact ownership to API to screen graph, separate unrelated artifact and ownership-only submitted change; setup session revoked"
    );
    Ok(true)
}
