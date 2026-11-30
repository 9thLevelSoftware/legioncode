use super::{ACTOR, Artifact, CHECK_ALL, PROJECT, Result};
use legion_contracts::{
    ids::{ProjectId, WorkflowCardId},
    workflow_board::{WorkflowBoardCheckStatus, WorkflowBoardTaskStatus, WorkflowCardDetail},
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) async fn prepare(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    original: &str,
) -> Result<WorkflowCardDetail> {
    let created = board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":"Correct ASCII label while preserving existing CLI","brief":"Bounded existing app change","intakeGoal":"change","sourceType":"idea","assistanceMode":"direct","workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access","wireframesEnabled":false}))?)?;
    let id = created.summary.card_id;
    let product = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":"brownfield-link","expectedRevision":product.revision,"expectedBaselineId":baseline,"action":{"type":"linkCard","cardId":id,"capabilityIds":["local-app"]}}))?)?;
    let current = detail(board, &id)?;
    let spec = board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":current.summary.revision,"brief":"Add --label Ada producing uppercase ADA; preserve existing no-argument readiness and --status ready byte-for-byte","brownfieldContext":context(),"acceptanceCriteria":[{"id":"AC-01","text":"ASCII label Ada is uppercase ADA"},{"id":"AC-02","text":"Default readiness and --status ready remain byte-identical"},{"id":"AC-03","text":"Human observes all three exact CLI modes"}],"constraints":["Only app.cjs may change","ASCII example only; no claim about Unicode or locale"],"sourceRefs":["app.cjs","verify.cjs"]}))?).await?;
    assert_source_basis(&spec.card, original)?;
    let approved = board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":spec.revision,"expectedDigest":spec.spec_digest}))?,ACTOR,session).await?;
    let plan = board.update_plan(&serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision,"lenses":lenses(),"alternatives":[{"id":"bounded","title":"One-file extension","summary":"Preserve two existing modes; add ASCII label","tradeoffs":"No general localization contract"},{"id":"rewrite","title":"Rewrite CLI","summary":"Replace existing behavior","tradeoffs":"Unnecessary preservation risk"}],"selectedAlternativeId":"bounded","selectionRationale":"Smallest observable behavior change","strategy":"outcomes","granularity":"balanced","tasks":[{"taskId":"label","title":"Correct label casing and preserve existing modes","filesAllowed":["app.cjs"],"verificationCommands":[["node","verify.cjs","change"],["node","verify.cjs","preserve"]],"testingMethod":"regression-first"}],"checks":[{"id":"change","criterionId":"AC-01","argv":["node","verify.cjs","change"]},{"id":"preserve","criterionId":"AC-02","argv":["node","verify.cjs","preserve"]}],"acMappings":[mapping("AC-01","change"),mapping("AC-02","preserve"),{"criterionId":"AC-03","method":"manual","acceptanceProcedure":{"id":"human-all-modes","procedure":CHECK_ALL,"expectedObservation":{"kind":"observation","text":"Exact default readiness newline, ready newline for --status, ADA newline for --label Ada, zero exit and empty stderr"},"phase":"preDelivery","boundary":"real","fixtures":["Existing committed app.cjs and verify.cjs"]}}]}))?).await?;
    board.approve_plan_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":plan.revision,"expectedPlanDigest":plan.plan_digest}))?,ACTOR,session).await?;
    detail(board, &id)
}

pub(super) async fn correct_and_accept(
    board: &ProjectWorkflowBoardService,
    session: &str,
    root: &Path,
    card: WorkflowCardDetail,
    original: &str,
) -> Result<(Artifact, String)> {
    let id = &card.summary.card_id;
    let execute = board.start_stage(&serde_json::from_value(json!({"cardId":id,"expectedRevision":card.summary.revision,"stage":"execute","taskId":"label"}))?).await?;
    fs::write(root.join("app.cjs"), super::WRONG)?;
    let red = board.run_planned_check(id.as_str(), "change", None).await?;
    let failed = red
        .check_receipts
        .iter()
        .find(|check| check.check_id == "change")
        .ok_or("real red receipt")?;
    assert_eq!(failed.status, WorkflowBoardCheckStatus::Failed);
    assert_eq!(failed.exit_code, Some(1));
    assert!(
        failed
            .stderr_excerpt
            .as_deref()
            .is_some_and(|text| text.contains("AssertionError"))
    );
    assert!(
        failed
            .stderr_excerpt
            .as_deref()
            .is_some_and(|text| text.contains("Ada") && text.contains("ADA")),
        "{:?}",
        failed.stderr_excerpt
    );
    fs::write(root.join("app.cjs"), super::FIXED)?;
    run_checks(board, id).await?;
    super::assert_all_modes(root)?;
    let diff = board.get_card_diff(&serde_json::from_value(
        json!({"cardId":id,"taskId":"label","includePatches":true}),
    )?)?;
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "app.cjs");
    assert_eq!(
        diff.files[0].contract_status,
        Some(legion_contracts::workflow_board::WorkflowBoardDiffFileContractStatus::Allowed)
    );
    let completed = board
        .complete_task_from_stage(
            id.as_str(),
            execute.stage_run_id.as_str(),
            "label",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        completed.task_executions[0].status,
        WorkflowBoardTaskStatus::Completed
    );
    assert_source_basis(&completed, original)?;
    let artifact = super::build_artifact(root)?;
    let checked = run_checks(board, id).await?;
    let review = board
        .start_stage(&serde_json::from_value(
            json!({"cardId":id,"expectedRevision":checked.summary.revision,"stage":"review"}),
        )?)
        .await?;
    assert_ne!(review.thread_id, execute.thread_id);
    let (reviewed,verdict) = board.record_review_from_stage(id.as_str(),review.stage_run_id.as_str(),"pass",Some("Independent controlled fixture review: current one-file change, two preservation behaviors, exact corrected ASCII label, unchanged Unicode uncertainty"),&[]).await?;
    assert_eq!(verdict, "pass");
    let delivered = accept_and_ship(board, session, &reviewed).await?;
    assert_eq!(
        delivered
            .delivery_receipt
            .commit_sha
            .as_deref()
            .map(|head| format!("git:{head}")),
        Some(artifact.source.clone())
    );
    assert_source_basis(&delivered.card, original)?;
    eprintln!(
        "BROWNFIELD_CARD_PROOF card={} redCheck={} correction=passed preservation=passed independentReview={} userShip={} uncertainty=Unicode/locale-unverified",
        id,
        failed.id.as_deref().unwrap_or("missing"),
        review.stage_run_id,
        delivered.delivery_receipt.id
    );
    Ok((artifact, delivered.delivery_receipt.id))
}
async fn accept_and_ship(
    board: &ProjectWorkflowBoardService,
    session: &str,
    card: &WorkflowCardDetail,
) -> Result<legion_contracts::workflow_board::WorkflowBoardApproveDeliveryResult> {
    let view = serde_json::to_value(card)?;
    let manual = view["acObservations"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["criterionId"] == "AC-03"))
        .ok_or("manual exact procedure")?;
    let accepted = board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"criterionId":"AC-03","verdict":"pass","note":"Executed default, --status and --label Ada; exact approved outputs, zero exits, empty stderr. ASCII only; Unicode and locale remain unverified.","expectedProcedureDigest":manual["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":view["shipReadiness"]["productSnapshotDigest"]}))?,ACTOR,session).await?;
    assert!(
        accepted.ship_readiness.ready,
        "{:?}",
        accepted.ship_readiness.blockers
    );
    let delivered = board.approve_delivery_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":accepted.revision,"expectedProductSnapshotDigest":accepted.ship_readiness.product_snapshot_digest,"note":"User approves bounded correction with preserved baseline and explicit uncertainty"}))?,ACTOR,session).await?;
    assert_eq!(delivered.delivery_approval.approved_by, ACTOR);
    assert_eq!(
        delivered.delivery_approval.approved_session.as_deref(),
        Some(session)
    );
    Ok(delivered)
}
async fn run_checks(
    board: &ProjectWorkflowBoardService,
    id: &WorkflowCardId,
) -> Result<WorkflowCardDetail> {
    board.run_planned_check(id.as_str(), "change", None).await?;
    let checked = board
        .run_planned_check(id.as_str(), "preserve", None)
        .await?;
    for check in ["change", "preserve"] {
        let receipt = checked
            .check_receipts
            .iter()
            .find(|row| row.check_id == check)
            .ok_or("real successful check")?;
        assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
        assert_eq!(receipt.exit_code, Some(0));
        assert!(receipt.id.is_some());
        assert!(receipt.log_ref.is_some());
    }
    Ok(checked)
}
fn detail(board: &ProjectWorkflowBoardService, id: &WorkflowCardId) -> Result<WorkflowCardDetail> {
    Ok(board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":PROJECT}),
    )?)?)
}
fn assert_source_basis(card: &WorkflowCardDetail, original: &str) -> Result {
    let view = serde_json::to_value(card)?;
    let basis = &view["spec"]["brownfieldContext"];
    let source = basis["sources"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["path"] == "app.cjs"))
        .ok_or("captured source")?;
    assert_eq!(source["digest"], original);
    assert_eq!(basis["observations"], context()["observations"]);
    assert_eq!(basis["preservation"], context()["preservation"]);
    assert_eq!(basis["intendedChanges"], context()["intendedChanges"]);
    assert_eq!(basis["uncertainties"], context()["uncertainties"]);
    Ok(())
}
fn context() -> Value {
    json!({"observations":[{"id":"existing","statement":"Source inspection and actual local baseline executions show no-argument readiness and --status ready behavior","sourcePaths":["app.cjs","verify.cjs"],"limitations":"Two local Node modes observed; this does not establish behavior on other Node versions, platforms or locales"}],"preservation":[{"id":"keep","statement":"Preserve exact readiness and status bytes, zero exits and empty stderr","observationIds":["existing"]}],"intendedChanges":[{"id":"label","statement":"Add --label Ada producing uppercase ADA followed by newline"}],"uncertainties":[{"id":"unicode","question":"How should Unicode and locale-dependent uppercase labels behave?","investigation":"Define locale requirements and add Unicode characterization examples before expanding scope","owner":"Maintainer","revisitWhen":"Before supporting non-ASCII or locale-sensitive labels"}]})
}
fn mapping(criterion: &str, check: &str) -> Value {
    json!({"criterionId":criterion,"method":"automated","checkIds":[check],"acceptanceProcedure":{"id":format!("check-{check}"),"procedure":format!("Run node verify.cjs {check}; the approved assertion script checks exact output, exit and stderr"),"expectedObservation":{"kind":"exitCode","exitCode":0},"phase":"preDelivery","boundary":"real","fixtures":[]}})
}
fn lenses() -> Vec<Value> {
    ["ux","functional","architecture","quality","infrastructure","delivery"].into_iter().map(|lens|json!({"lens":lens,"applicable":true,"summary":"Bounded existing CLI correction with real preservation and separate installed proof"})).collect()
}
