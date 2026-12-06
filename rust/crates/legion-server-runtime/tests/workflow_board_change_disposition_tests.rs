#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use legion_contracts::workflow_board::{
    WorkflowBoardApprovalStatus, WorkflowBoardChangeDisposition, WorkflowBoardGetCardInput,
    WorkflowBoardProposeAmendmentInput, WorkflowBoardRetryStepInput, WorkflowBoardTaskStatus,
    WorkflowCardDetail,
};
use m3_support::{m3_task, setup_approved_m3_card};
use serde_json::json;
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[tokio::test]
async fn classified_task_retry_and_refinement_round_trip_through_service_readback() -> TestResult {
    let (_tmp, orchestrator, board, _repo) = setup_m2_board()?;
    let mappings = serde_json::from_value(
        json!([{"criterionId":"AC-01","method":"manual","procedure":"Inspect the approved result"}]),
    )?;
    let (card, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        vec![],
        mappings,
    ))
    .await?;
    let get = WorkflowBoardGetCardInput {
        card_id: card.clone(),
        project_id: None,
    };
    let before = board.get_card_detail(&get)?;
    let spec = before.spec_approval.clone().ok_or("Spec approval")?;
    let plan = before.plan_approval.clone().ok_or("Plan approval")?;
    assert!(
        before
            .revisions
            .iter()
            .all(|entry| entry.change_disposition.is_none())
    );
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "UPDATE workflow_board_tasks SET status='failed' WHERE card_id=?1 AND task_id='TSK-1'",
            [card.as_str()],
        )?;
    }
    let retry: WorkflowBoardRetryStepInput = serde_json::from_value(
        json!({"cardId":card,"expectedRevision":revision,"stepKind":"task","targetId":"TSK-1","reason":"Correct the implementation against unchanged intent","changeDisposition":"defect"}),
    )?;
    let retried = board.retry_step(&retry).await?;
    assert_eq!(retried.card.spec_approval.as_ref(), Some(&spec));
    assert_eq!(retried.card.plan_approval.as_ref(), Some(&plan));
    assert_eq!(
        retried
            .card
            .task_executions
            .iter()
            .find(|task| task.task_id == "TSK-1")
            .ok_or("task")?
            .status,
        WorkflowBoardTaskStatus::Todo
    );
    assert_eq!(retried.card.stage_runs, vec![]);
    assert!(
        retried
            .card
            .revisions
            .iter()
            .any(|entry| entry.revision == retried.revision
                && entry.change_disposition == Some(WorkflowBoardChangeDisposition::Defect))
    );
    let reloaded = board.get_card_detail(&get)?;
    assert!(
        reloaded
            .revisions
            .iter()
            .any(|entry| entry.change_disposition == Some(WorkflowBoardChangeDisposition::Defect))
    );
    let amendment: WorkflowBoardProposeAmendmentInput = serde_json::from_value(
        json!({"cardId":card,"expectedRevision":retried.revision,"targetStage":"plan","reason":"Refine implementation while preserving accepted intent","changeDisposition":"implementationRefinement"}),
    )?;
    let refined = board
        .propose_amendment(&amendment, "human-reviewer")
        .await?;
    assert_eq!(refined.spec_approval.as_ref(), Some(&spec));
    assert_eq!(
        refined.plan_approval.as_ref().ok_or("Plan receipt")?.id,
        plan.id
    );
    assert_eq!(
        refined.plan_approval.as_ref().ok_or("Plan receipt")?.status,
        WorkflowBoardApprovalStatus::Stale
    );
    assert_eq!(
        refined.amendment.change_disposition,
        Some(WorkflowBoardChangeDisposition::ImplementationRefinement)
    );
    let reloaded = board.get_card_detail(&get)?;
    assert_refinement_readback(&reloaded, refined.amendment.id.as_str(), refined.revision);
    Ok(())
}

fn assert_refinement_readback(detail: &WorkflowCardDetail, amendment_id: &str, revision: u64) {
    assert!(
        detail
            .amendments
            .iter()
            .any(|record| record.id == amendment_id
                && record.change_disposition
                    == Some(WorkflowBoardChangeDisposition::ImplementationRefinement))
    );
    assert!(
        detail
            .revisions
            .iter()
            .any(|entry| entry.revision == revision
                && entry.change_disposition
                    == Some(WorkflowBoardChangeDisposition::ImplementationRefinement))
    );
    assert!(
        detail
            .revisions
            .iter()
            .any(|entry| entry.change_disposition.is_none())
    );
    assert_eq!(detail.stage_runs, vec![]);
}
