use super::{ACTOR, Artifact, PROJECT};
use legion_contracts::{
    ids::{ProjectId, WorkflowCardId},
    workflow_board::{WorkflowBoardStageRunStage, WorkflowCardDetail},
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PROCEDURE: &str = "Run node app.cjs from the exact local workspace; inspect zero exit and exact stdout LOCAL_RELEASE_READY followed by newline, with empty stderr.";

pub(super) async fn approve_change(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    workspace: &Path,
    orchestrator: Option<&std::sync::Arc<legion_orchestrator::Orchestrator>>,
) -> Result<(Artifact, String)> {
    let card = Box::pin(prepare_card(board, session, baseline)).await?;
    let execute = board
        .start_stage(&stage(
            &card,
            WorkflowBoardStageRunStage::Execute,
            Some("payload"),
        )?)
        .await?;
    let before = Command::new("node")
        .arg("app.cjs")
        .current_dir(workspace)
        .output()?;
    assert!(
        !before.status.success(),
        "test-first command must fail before payload exists"
    );
    fs::write(
        workspace.join("app.cjs"),
        "process.stdout.write('LOCAL_RELEASE_READY\\n');\n",
    )?;
    let after = Command::new("node")
        .arg("app.cjs")
        .current_dir(workspace)
        .output()?;
    assert!(after.status.success());
    assert_eq!(after.stdout, super::OUTPUT);
    assert_eq!(after.stderr, b"");
    assert_allowed_source_edit(board, &card.summary.card_id)?;
    board
        .run_planned_check(card.summary.card_id.as_str(), "run-payload", None)
        .await?;
    let completed = board
        .complete_task_from_stage(
            card.summary.card_id.as_str(),
            execute.stage_run_id.as_str(),
            "payload",
            "completed",
            None,
        )
        .await?;
    let artifact = super::build_artifact(workspace)?;
    let checked = board
        .run_planned_check(
            card.summary.card_id.as_str(),
            "run-payload",
            Some(completed.summary.revision),
        )
        .await?;
    assert_native_task_evidence(&completed, &checked, &artifact)?;
    let review = board
        .start_stage(&stage(&checked, WorkflowBoardStageRunStage::Review, None)?)
        .await?;
    assert_ne!(review.thread_id, execute.thread_id);
    let (reviewed,verdict) = board.record_review_from_stage(card.summary.card_id.as_str(),review.stage_run_id.as_str(),"pass",Some("Controlled independent fixture review of the exact current payload and approved contract"),&[]).await?;
    assert_eq!(verdict, "pass");
    let view = serde_json::to_value(&reviewed)?;
    let accepted = board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":reviewed.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Executed the exact authored procedure: exit zero, empty stderr, byte-exact LOCAL_RELEASE_READY newline","expectedProcedureDigest":view["acObservations"][0]["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":view["shipReadiness"]["productSnapshotDigest"]}))?,ACTOR,session).await?;
    assert!(
        accepted.ship_readiness.ready,
        "{:?}",
        accepted.ship_readiness.blockers
    );
    super::native_pre::drain(orchestrator).await?;
    let delivered = board.approve_delivery_authenticated(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":accepted.revision,"expectedProductSnapshotDigest":accepted.ship_readiness.product_snapshot_digest,"note":"Accept exact locally checked source change for release integration"}))?,ACTOR,session).await?;
    assert_eq!(delivered.delivery_approval.approved_by, ACTOR);
    assert_eq!(
        delivered.delivery_approval.approved_session.as_deref(),
        Some(session)
    );
    assert_eq!(delivered.delivery_receipt.approved_by, ACTOR);
    assert_eq!(
        delivered
            .delivery_receipt
            .commit_sha
            .as_deref()
            .map(|head| format!("git:{head}")),
        Some(artifact.source.clone())
    );
    assert!(delivered.delivery_receipt.review_id.is_some());
    assert_ne!(
        delivered.delivery_receipt.product_snapshot_digest,
        "fixture-upstream-snapshot"
    );
    Ok((artifact, delivered.delivery_receipt.id))
}

pub(super) async fn prepare_card(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
) -> Result<WorkflowCardDetail> {
    let created = board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":"Implement exact local payload","brief":"Journey: Install the exact local package and run app.cjs.\nRecovery: reject mismatched bytes and reinstall the exact package.\nExclusions: network and external deployment.\nConstraints: local Node and exact bytes.\nAcceptance: AC-01 exact readiness marker","sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"direct","wireframesEnabled":false,"workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access"}))?)?;
    let id = created.summary.card_id;
    let product = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":"local-link","expectedRevision":product.revision,"expectedBaselineId":baseline,"action":{"type":"linkCard","cardId":id,"capabilityIds":["local-app"]}}))?)?;
    let current = detail(board, &id)?;
    let decided = Box::pin(super::contextual_decision::resolve(
        board, session, &current,
    ))
    .await?;
    super::design::accept_decided_design(board, session, baseline, &decided)?;
    let current = detail(board, &id)?;
    let spec = board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":current.summary.revision,"brief":"Implement app.cjs so Node emits exact LOCAL_RELEASE_READY newline and exits zero with empty stderr","acceptanceCriteria":[{"id":"AC-01","text":"Exact local Node payload emits its readiness marker and exits successfully"}],"constraints":["No network, external deployment or automatic commit",super::contextual_decision::OUTCOME],"missingDecisions":[],"sourceRefs":["README.md",format!("decision:{}:{}",id,decided["decisionId"].as_str().ok_or("decision id")?)]}))?).await?;
    let approved = board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":spec.revision,"expectedDigest":spec.spec_digest}))?,ACTOR,session).await?;
    let plan = board.update_plan(&serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision,"lenses":lenses(),"alternatives":[{"id":"direct","title":"Direct entrypoint","summary":"One inert local Node entrypoint","tradeoffs":"Smallest demonstrable installable artifact"},{"id":"service","title":"Local service","summary":"Add a server","tradeoffs":"Unnecessary listening endpoint"}],"selectedAlternativeId":"direct","selectionRationale":"No service or dependency needed","strategy":"outcomes","granularity":"balanced","tasks":[{"taskId":"payload","title":"Write exact local entrypoint","filesAllowed":["app.cjs"],"verificationCommands":[["node","app.cjs"]],"testingMethod":"test-first"}],"checks":[{"id":"run-payload","criterionId":"AC-01","argv":["node","app.cjs"],"description":"Execute the actual fixture entrypoint"}],"acMappings":[{"criterionId":"AC-01","method":"manual","acceptanceProcedure":{"id":"payload-output","procedure":PROCEDURE,"expectedObservation":{"kind":"observation","text":"Exit zero, empty stderr, exact stdout LOCAL_RELEASE_READY followed by newline"},"phase":"preDelivery","boundary":"real","fixtures":["app.cjs"]}}]}))?).await?;
    board.approve_plan_authenticated(&serde_json::from_value(json!({"cardId":id,"expectedRevision":plan.revision,"expectedPlanDigest":plan.plan_digest}))?,ACTOR,session).await?;
    let detail = detail(board, &id)?;
    let view = serde_json::to_value(&detail)?;
    assert_eq!(view["specApproval"]["approvedBy"], ACTOR);
    assert_eq!(view["planApproval"]["approvedBy"], ACTOR);
    Ok(detail)
}

fn detail(board: &ProjectWorkflowBoardService, id: &WorkflowCardId) -> Result<WorkflowCardDetail> {
    Ok(board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":PROJECT}),
    )?)?)
}
fn stage(
    card: &WorkflowCardDetail,
    stage: WorkflowBoardStageRunStage,
    task: Option<&str>,
) -> Result<legion_contracts::workflow_board::WorkflowBoardStartStageInput> {
    let mut request = json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"stage":stage});
    if let Some(task) = task {
        request["taskId"] = json!(task);
    }
    Ok(serde_json::from_value(request)?)
}
fn lenses() -> Vec<Value> {
    ["ux","functional","architecture","quality","infrastructure","delivery"].into_iter().map(|lens|json!({"lens":lens,"applicable":true,"summary":"Bounded inert local payload with exact execution and install proof"})).collect()
}

fn assert_native_task_evidence(
    card: &WorkflowCardDetail,
    checked: &WorkflowCardDetail,
    artifact: &Artifact,
) -> Result<()> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCheckStatus, WorkflowBoardFileContractStatus, WorkflowBoardTaskStatus,
    };
    let task = card
        .task_executions
        .iter()
        .find(|task| task.task_id == "payload")
        .ok_or("native task execution")?;
    assert_eq!(task.status, WorkflowBoardTaskStatus::Completed);
    let contract = card
        .file_contract_reports
        .iter()
        .find(|report| report.task_id == "payload")
        .ok_or("file contract report")?;
    assert_eq!(contract.status, WorkflowBoardFileContractStatus::Clean);
    assert_eq!(contract.allowed_files, vec!["app.cjs"]);
    assert_eq!(contract.unexpected_files, Vec::<String>::new());
    assert_eq!(contract.forbidden_files, Vec::<String>::new());
    let check = checked
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "run-payload")
        .ok_or("native Node receipt")?;
    assert_eq!(check.status, WorkflowBoardCheckStatus::Passed);
    assert_eq!(check.exit_code, Some(0));
    assert_eq!(check.stdout_excerpt.as_deref(), Some("LOCAL_RELEASE_READY"));
    assert!(check.log_ref.is_some());
    assert!(check.id.is_some());
    assert_eq!(
        check
            .commit_sha
            .as_deref()
            .map(|head| format!("git:{head}")),
        Some(artifact.source.clone())
    );
    Ok(())
}

fn assert_allowed_source_edit(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
) -> Result<()> {
    use legion_contracts::workflow_board::WorkflowBoardDiffFileContractStatus;
    let diff = board.get_card_diff(&serde_json::from_value(
        json!({"cardId":card,"taskId":"payload","includePatches":true}),
    )?)?;
    assert!(!diff.truncated);
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "app.cjs");
    assert_eq!(
        diff.files[0].contract_status,
        Some(WorkflowBoardDiffFileContractStatus::Allowed)
    );
    Ok(())
}
