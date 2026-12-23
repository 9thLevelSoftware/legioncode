use super::{TestResult, m3_support};
use legion_contracts::workflow_board::{
    WorkflowBoardApproveDeliveryResult, WorkflowBoardStageRunStage,
};
use legion_orchestrator::Orchestrator;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::json;

pub(super) async fn accept_current_source(
    orch: &std::sync::Arc<Orchestrator>,
    board: &ProjectWorkflowBoardService,
) -> Result<WorkflowBoardApproveDeliveryResult, Box<dyn std::error::Error>> {
    let (card,revision)=Box::pin(m3_support::setup_approved_m3_card(board,None,vec![m3_support::m3_task("task",vec!["README.md"],vec![],&[])],vec![],vec![serde_json::from_value(json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect actual local source"}))?])).await?;
    let execute = board
        .start_stage(&serde_json::from_value(
            json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"task"}),
        )?)
        .await?;
    board
        .complete_task_from_stage(
            card.as_str(),
            execute.stage_run_id.as_str(),
            "task",
            "completed",
            None,
        )
        .await?;
    let completed =
        crate::unchanged_support::confirm_unchanged_task(orch, board, card.as_str(), "task")
            .await?;
    let review=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":completed.summary.revision,"stage":WorkflowBoardStageRunStage::Review}))?).await?;
    let (reviewed, _) = board
        .record_review_from_stage(
            card.as_str(),
            review.stage_run_id.as_str(),
            "pass",
            Some("Inspected actual local source"),
            &[],
        )
        .await?;
    let worker = orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "commit-acceptance".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    let accepted=board.record_manual_acceptance(&serde_json::from_value(json!({"cardId":card,"expectedRevision":reviewed.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Verified actual bytes"}))?,"client").await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("commit-reviewer"),
        )?
    };
    Ok(board
        .approve_delivery_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":accepted.revision}))?,
            &human.subject,
            &human.session_id,
        )
        .await?)
}

#[tokio::test]
async fn hidden_dirty_native_acceptance_is_not_exact_commit_integration_evidence() -> TestResult {
    let (_temp, orch, board, root) = super::setup_m2_board()?;
    let head = super::git(&root, &["rev-parse", "HEAD"])?;
    super::git(&root, &["update-index", "--assume-unchanged", "README.md"])?;
    std::fs::write(
        std::path::Path::new(&root).join("README.md"),
        "Hidden locally accepted bytes\n",
    )?;
    assert_eq!(super::git(&root, &["diff", "--name-only", "HEAD"])?, "");
    let accepted = Box::pin(accept_current_source(&orch, &board)).await?;
    assert_eq!(
        accepted.delivery_receipt.product_snapshot_digest,
        legion_workflows::sha256_prefixed(format!("HEAD\0{head}\0").as_bytes())
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let baseline = super::baseline(&conn)?;
    drop(conn);
    let request = |id: &str, revision, action| {
        serde_json::from_value::<
            legion_contracts::workflow_board::release::ProductReleaseCommandInput,
        >(
            json!({"projectId":super::PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":baseline,"action":action}),
        )
    };
    let created=board.apply_release_command("local","local",&request("hidden-candidate",0,json!({"type":"createCandidate","content":{"title":"Release","acceptedChangeReceiptIds":[accepted.delivery_receipt.id],"capabilityIds":["service"],"artifactIdentity":"build:hidden","sourceIdentity":format!("commit:{head}"),"destination":"fixture","criteria":[{"id":"ready","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Observe ready","expectedObservation":"Ready","accessReady":true}]}}))?)?;
    let candidate = created.current_candidate.ok_or("candidate")?;
    let observed = request(
        "hidden-proof",
        created.revision,
        json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"integration","integratedReceiptIds":[accepted.delivery_receipt.id],"artifactIdentity":"build:hidden","sourceIdentity":format!("commit:{head}"),"destination":"fixture","result":"passed","boundary":"real","procedure":"Verify Git membership","observationSummary":"Claim exact commit","limitations":"Local Git only","gitIntegrationAnchor":head}}),
    )?;
    assert!(
        board
            .apply_release_command("local", "local", &observed)
            .is_err(),
        "An accepted HEAD-alias snapshot cannot identify index-hidden dirty bytes as the exact accepted commit"
    );
    Ok(())
}
