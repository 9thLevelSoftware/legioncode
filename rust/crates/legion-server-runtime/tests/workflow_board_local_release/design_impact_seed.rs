use super::{ACTOR, PROJECT, TestResult, accept_target, lifecycle, setup_m2_board};
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::ProductDesignCommandInput;
use serde_json::json;
use std::{fs, io::Write as _, path::Path};

#[tokio::test]
async fn design_impact_client_fixture_retains_authentic_linked_approved_plan() -> TestResult {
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
    let card = Box::pin(lifecycle::prepare_card(&board, &session, &baseline)).await?;
    let project = ProjectId::new(PROJECT)?;
    let before = board.get_design(&project)?;
    let accepted = before.accepted.ok_or("accepted Design")?;
    let mut content = accepted.content.clone();
    content.title = "Review the downstream impact of revised recovery".into();
    content.artifacts[0].content.push_str(" The proposed recovery revision explicitly requires the operator to inspect every linked approved Plan before publishing this replacement; existing accepted behavior remains in force until acceptance.");
    let apply = |command: &str, action| -> Result<_, Box<dyn std::error::Error>> {
        let input: ProductDesignCommandInput = serde_json::from_value(json!({
            "projectId":PROJECT,"commandId":command,
            "expectedRevision":board.get_design(&project)?.revision,
            "expectedBaselineId":baseline,"action":action,
        }))?;
        Ok(board.apply_design_command(ACTOR, &session, &input)?)
    };
    let saved = apply(
        "impact-client-save",
        json!({"type":"saveDraft","content":content}),
    )?;
    let draft = saved.draft.ok_or("replacement draft")?;
    let submitted = apply(
        "impact-client-submit",
        json!({"type":"submitDraft","designId":draft.design_id}),
    )?;
    assert!(
        submitted
            .draft
            .as_ref()
            .ok_or("submitted")?
            .review
            .is_none()
    );
    let impact = submitted.downstream_impact.as_ref().ok_or("impact")?;
    assert!(impact.complete);
    assert!(impact.replaces_accepted_design);
    assert_eq!(impact.affected_work.len(), 1);
    assert_eq!(
        impact.affected_work[0].card_id,
        card.summary.card_id.as_str()
    );
    let card_view = serde_json::to_value(&card)?;
    let approval_id = card_view["planApproval"]["id"]
        .as_str()
        .ok_or("Plan approval ID")?;
    assert_eq!(
        impact.affected_work[0].approval_ids,
        vec![approval_id.to_owned()]
    );
    assert_eq!(card_view["planApproval"]["status"], "valid");
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        assert!(legion_persistence::auth_mutations::revoke_session(
            &conn, &session
        )?);
    }
    if write_manifest(&json!({
        "home":temp.path(),"workspace":workspace,"projectId":PROJECT,
        "cardId":card.summary.card_id,"cardRevision":card.summary.revision,
        "cardStage":card.summary.stage,"planApprovalId":approval_id,
        "planDigest":card.plan.as_ref().ok_or("Plan")?.plan_digest,
        "baselineId":baseline,"acceptedDesignId":accepted.design_id,
        "acceptedDesignDigest":accepted.digest,"replacementDesignId":draft.design_id,
        "replacementDesignDigest":draft.digest,"designRevision":submitted.revision,
        "downstreamImpact":impact,"fixtureSessionRevoked":true,
    }))? {
        let _ = temp.keep();
    }
    Ok(())
}

fn write_manifest(record: &serde_json::Value) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_DESIGN_IMPACT_FIXTURE_MANIFEST") else {
        return Ok(false);
    };
    let manifest = Path::new(&manifest);
    if !manifest.is_absolute() || manifest.exists() {
        return Err("Expected an absolute create-new Design impact fixture manifest".into());
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    eprintln!(
        "DESIGN_IMPACT_CLIENT_FIXTURE retained a submitted replacement and one authentic linked approved Plan; fixture session revoked; no review or acceptance recorded"
    );
    Ok(true)
}
