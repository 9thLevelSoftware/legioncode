use super::{ACTOR, Artifact, PROJECT};
use legion_contracts::{
    ids::{ProjectId, WorkflowCardId},
    workflow_board::{
        WorkflowBoardCheckStatus, WorkflowBoardFileContractStatus, WorkflowBoardTaskStatus,
        WorkflowCardDetail,
    },
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CHECK: &str = "verify-status.cjs";
const CHECK_STATUS: &str = "--status-only";
const VERIFY: &str = r"const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const cases = [[['--status'], 'LOCAL_STATUS_READY\n']];
if (!process.argv.includes('--status-only')) {
  cases.unshift([[], 'LOCAL_RELEASE_READY\n']);
}
for (const [args, expected] of cases) {
  const result = spawnSync(process.execPath, ['app.cjs', ...args], { encoding: 'utf8' });
  assert.equal(result.status, 0);
  assert.equal(result.stderr, '');
  assert.equal(result.stdout, expected);
}
";
const PROCEDURE: &str = "Run node app.cjs and node app.cjs --status from the exact committed local workspace. Require zero exits, empty stderr, exact LOCAL_RELEASE_READY newline by default and LOCAL_STATUS_READY newline for --status.";
const APP: &str = "if (process.argv[2] === '--status') process.stdout.write('LOCAL_STATUS_READY\\n'); else process.stdout.write('LOCAL_RELEASE_READY\\n');\n";

pub(super) async fn approve_status_change(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    workspace: &Path,
    orchestrator: Option<&std::sync::Arc<legion_orchestrator::Orchestrator>>,
) -> Result<(Artifact, String)> {
    let status_root = prepare_worktree(workspace)?;
    let card = Box::pin(prepare_card(board, session, baseline, &status_root)).await?;
    let id = &card.summary.card_id;
    let execute=board.start_stage(&serde_json::from_value(json!({"cardId":id,"expectedRevision":card.summary.revision,"stage":"execute","taskId":"status"}))?).await?;
    let red = board
        .run_planned_check(id.as_str(), "run-status", None)
        .await?;
    assert_eq!(check(&red)?.status, WorkflowBoardCheckStatus::Failed);
    assert_eq!(check(&red)?.exit_code, Some(1));
    fs::write(status_root.join("app.cjs"), APP)?;
    let diff = board.get_card_diff(&serde_json::from_value(
        json!({"cardId":id,"taskId":"status","includePatches":true}),
    )?)?;
    assert!(!diff.truncated);
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "app.cjs");
    assert_eq!(
        diff.files[0].contract_status,
        Some(legion_contracts::workflow_board::WorkflowBoardDiffFileContractStatus::Allowed)
    );
    let green = board
        .run_planned_check(id.as_str(), "run-status", None)
        .await?;
    assert_eq!(check(&green)?.status, WorkflowBoardCheckStatus::Passed);
    let completed = board
        .complete_task_from_stage(
            id.as_str(),
            execute.stage_run_id.as_str(),
            "status",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        completed.task_executions[0].status,
        WorkflowBoardTaskStatus::Completed
    );
    assert_eq!(
        completed.file_contract_reports[0].status,
        WorkflowBoardFileContractStatus::Clean
    );
    let artifact = super::build_artifact(&status_root)?;
    let checked = board
        .run_planned_check(id.as_str(), "run-status", Some(completed.summary.revision))
        .await?;
    let receipt = check(&checked)?;
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    assert_eq!(receipt.exit_code, Some(0));
    assert_ne!(receipt.id, check(&green)?.id);
    assert_eq!(
        receipt
            .commit_sha
            .as_ref()
            .map(|head| format!("git:{head}")),
        Some(artifact.source.clone())
    );
    let review = board
        .start_stage(&serde_json::from_value(
            json!({"cardId":id,"expectedRevision":checked.summary.revision,"stage":"review"}),
        )?)
        .await?;
    assert_ne!(review.thread_id, execute.thread_id);
    let (reviewed,verdict)=board.record_review_from_stage(id.as_str(),review.stage_run_id.as_str(),"pass",Some("Controlled independent fixture review of exact committed --status output, preserved default output and one-file allowed scope"),&[]).await?;
    assert_eq!(verdict, "pass");
    super::native_pre::drain(orchestrator).await?;
    let delivered = accept_and_ship(board, session, &reviewed).await?;
    assert_eq!(
        delivered
            .delivery_receipt
            .commit_sha
            .as_ref()
            .map(|head| format!("git:{head}")),
        Some(artifact.source.clone())
    );
    assert_eq!(
        delivered.delivery_receipt.review_id.as_deref(),
        reviewed
            .review_report
            .as_ref()
            .map(|report| report.review_id.as_str())
    );
    eprintln!(
        "GREENFIELD_STATUS_PROOF card={} worktree={} redCheck={} committedCheck={} independentReview={} humanShip={} source={}",
        id,
        status_root.display(),
        check(&red)?.id.as_deref().unwrap_or("missing"),
        receipt.id.as_deref().unwrap_or("missing"),
        review.stage_run_id,
        delivered.delivery_receipt.id,
        artifact.source
    );
    Ok((artifact, delivered.delivery_receipt.id))
}

fn prepare_worktree(workspace: &Path) -> Result<PathBuf> {
    let path = workspace
        .parent()
        .ok_or("fixture workspace parent")?
        .join("local-status-worktree");
    super::git(
        workspace,
        &[
            "worktree",
            "add",
            "-b",
            "fixture/local-status",
            path.to_str().ok_or("fixture worktree path")?,
            "HEAD",
        ],
    )?;
    assert!(path.join("app.cjs").is_file());
    fs::write(path.join(CHECK), VERIFY)?;
    super::git(&path, &["add", CHECK])?;
    super::git(
        &path,
        &[
            "-c",
            "core.hooksPath=.git/no-fixture-hooks",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Prepare exact status verifier fixture",
        ],
    )?;
    for argv in [
        vec!["node".to_owned(), CHECK.to_owned(), CHECK_STATUS.to_owned()],
        vec!["node".to_owned(), CHECK.to_owned()],
    ] {
        assert!(legion_contracts::workflow_board::is_valid_argv_command(
            &argv
        ));
    }
    Ok(path)
}

async fn prepare_card(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    root: &Path,
) -> Result<WorkflowCardDetail> {
    let created=board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":"Add local status while preserving default readiness","brief":"Extend the accepted local app with exact --status output","sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"direct","wireframesEnabled":false,"workspaceStrategy":{"type":"existing_worktree","worktreePath":root.to_string_lossy(),"branch":"fixture/local-status"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access"}))?)?;
    let id = created.summary.card_id;
    let product = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":"local-status-link","expectedRevision":product.revision,"expectedBaselineId":baseline,"action":{"type":"linkCard","cardId":id,"capabilityIds":["local-status"]}}))?)?;
    let current = detail(board, &id)?;
    let spec=board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":current.summary.revision,"brief":"Preserve no-argument LOCAL_RELEASE_READY newline and add --status LOCAL_STATUS_READY newline, both exiting zero with empty stderr","acceptanceCriteria":[{"id":"AC-02","text":"Status output is exact and the accepted default behavior is preserved"}],"constraints":["Only app.cjs may change","No network or external deployment"],"sourceRefs":["app.cjs",CHECK]}))?).await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":spec.revision,"expectedDigest":spec.spec_digest}))?,ACTOR,session).await?;
    let plan=board.update_plan(&serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision,"lenses":lenses(),"alternatives":[{"id":"extend","title":"Extend the existing entrypoint","summary":"Keep default behavior and add one flag","tradeoffs":"One local option"},{"id":"service","title":"Add a status service","summary":"Start another process","tradeoffs":"Unnecessary listening endpoint"}],"selectedAlternativeId":"extend","selectionRationale":"A single optional flag preserves the original entrypoint","strategy":"outcomes","granularity":"balanced","tasks":[{"taskId":"status","title":"Add status with default behavior preservation","filesAllowed":["app.cjs"],"verificationCommands":[["node",CHECK,CHECK_STATUS]],"testingMethod":"regression-first"}],"checks":[{"id":"run-status","criterionId":"AC-02","argv":["node",CHECK,CHECK_STATUS],"description":"Assert exact status output in a real Node child"}],"acMappings":[{"criterionId":"AC-02","method":"manual","acceptanceProcedure":{"id":"status-and-preservation","procedure":PROCEDURE,"expectedObservation":{"kind":"observation","text":"Exact default LOCAL_RELEASE_READY newline and --status LOCAL_STATUS_READY newline, zero exits and empty stderr"},"phase":"preDelivery","boundary":"real","fixtures":["app.cjs"]}}]}))?).await?;
    board.approve_plan_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":plan.revision,"expectedPlanDigest":plan.plan_digest}))?,ACTOR,session).await?;
    Box::pin(refine_preservation_check(
        board,
        session,
        detail(board, &id)?,
    ))
    .await
}

async fn refine_preservation_check(
    board: &ProjectWorkflowBoardService,
    session: &str,
    card: WorkflowCardDetail,
) -> Result<WorkflowCardDetail> {
    let id = &card.summary.card_id;
    let previous = card.plan_approval.as_ref().ok_or("initial Plan approval")?;
    let amended=board.propose_amendment(&serde_json::from_value(json!({"cardId":id,"expectedRevision":card.summary.revision,"targetStage":"plan","changeDisposition":"implementationRefinement","reason":"Expand executable verification to cover the already accepted default behavior alongside the new status flag"}))?,ACTOR).await?;
    assert_eq!(amended.spec_approval, card.spec_approval);
    assert_eq!(
        amended.plan_approval.as_ref().ok_or("stale Plan")?.status,
        legion_contracts::workflow_board::WorkflowBoardApprovalStatus::Stale
    );
    let revised=board.update_plan(&serde_json::from_value(json!({"cardId":id,"expectedRevision":amended.revision,"strategyRationale":"One implementation task must preserve the first capability while adding the second; the executable assertion now checks both approved behaviors","tasks":[{"taskId":"status","title":"Add status with executable default behavior preservation","filesAllowed":["app.cjs"],"verificationCommands":[["node",CHECK]],"testingMethod":"regression-first"}],"checks":[{"id":"run-status","criterionId":"AC-02","argv":["node",CHECK],"description":"Assert exact default and status outputs in real Node children"}]}))?).await?;
    let approved=board.approve_plan_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":revised.revision,"expectedPlanDigest":revised.plan_digest}))?,ACTOR,session).await?;
    assert_ne!(approved.plan_approval.id, previous.id);
    assert_eq!(approved.card.spec_approval, card.spec_approval);
    detail(board, id)
}

async fn accept_and_ship(
    board: &ProjectWorkflowBoardService,
    session: &str,
    card: &WorkflowCardDetail,
) -> Result<legion_contracts::workflow_board::WorkflowBoardApproveDeliveryResult> {
    let view = serde_json::to_value(card)?;
    let accepted=board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"criterionId":"AC-02","verdict":"pass","note":"Executed the exact native Node assertion after the final commit: default LOCAL_RELEASE_READY newline and --status LOCAL_STATUS_READY newline, zero exits, empty stderr","expectedProcedureDigest":view["acObservations"][0]["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":view["shipReadiness"]["productSnapshotDigest"]}))?,ACTOR,session).await?;
    assert!(
        accepted.ship_readiness.ready,
        "{:?}",
        accepted.ship_readiness.blockers
    );
    let delivered=board.approve_delivery_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":accepted.revision,"expectedProductSnapshotDigest":accepted.ship_readiness.product_snapshot_digest,"note":"Accept exact status extension and preserved default behavior for integration"}))?,ACTOR,session).await?;
    assert_eq!(delivered.delivery_approval.approved_by, ACTOR);
    assert_eq!(
        delivered.delivery_approval.approved_session.as_deref(),
        Some(session)
    );
    Ok(delivered)
}

fn detail(board: &ProjectWorkflowBoardService, id: &WorkflowCardId) -> Result<WorkflowCardDetail> {
    Ok(board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":PROJECT}),
    )?)?)
}
fn check(
    card: &WorkflowCardDetail,
) -> Result<&legion_contracts::workflow_board::WorkflowBoardPlannedCheckReceipt> {
    card.check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "run-status")
        .ok_or_else(|| "real status check receipt".into())
}
fn lenses() -> Vec<Value> {
    ["ux","functional","architecture","quality","infrastructure","delivery"].into_iter().map(|lens|json!({"lens":lens,"applicable":true,"summary":"One additional local mode preserves the accepted default; exact real process checks and installation cover both capabilities"})).collect()
}
