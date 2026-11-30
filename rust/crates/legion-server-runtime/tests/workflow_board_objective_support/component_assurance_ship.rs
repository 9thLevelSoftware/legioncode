use super::{Context, TestResult};
use legion_contracts::ids::WorkflowCardId;
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_server_runtime::{ProjectWorkflowBoardService, RuntimeOutboxExecutor};
use serde_json::json;

pub(super) async fn prove(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
) -> TestResult {
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let execution = board
        .start_stage(&serde_json::from_value(json!({"cardId":card,
        "expectedRevision":current.summary.revision,"stage":"execute","taskId":"task",
        "modelSelection":super::super::support::replay_model(),"runtimeMode":"full-access",
        "interactionMode":"default","workspaceStrategy":{"type":"root"}}))?)
        .await?;
    let checked = board
        .run_planned_check(card.as_str(), "task-command-0", Some(execution.revision))
        .await?;
    let check = checked
        .check_receipts
        .iter()
        .find(|r| r.check_id == "task-command-0")
        .ok_or("task Check")?;
    assert_eq!(check.exit_code, Some(0));
    assert!(check.criterion_id.is_none());
    let worker = context.orchestrator.manual_outbox_worker(
        RuntimeOutboxExecutor::new(context.orchestrator.clone()),
        OutboxWorkerOptions {
            worker_id: "assurance-ship-task".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    assert_eq!(
        serde_json::to_value(current.task_executions[0].status)?,
        json!("completed")
    );
    let review = board
        .start_stage(&serde_json::from_value(json!({"cardId":card,
        "expectedRevision":current.summary.revision,"stage":"review",
        "modelSelection":super::super::support::replay_model(),"runtimeMode":"full-access",
        "interactionMode":"default","workspaceStrategy":{"type":"root"}}))?)
        .await?;
    assert_ne!(review.thread_id, execution.thread_id);
    let (reviewed,verdict)=board.record_review_from_stage(card.as_str(),review.stage_run_id.as_str(),"pass",
        Some("Controlled independent native review checked current source-bound component evidence."),&[]).await?;
    assert_eq!(verdict, "pass");
    assert!(
        reviewed
            .ship_readiness
            .as_ref()
            .is_some_and(|state| state.ready)
    );
    Box::pin(approve_with_current_assets(
        board,
        card,
        actor,
        context,
        reviewed.summary.revision,
    ))
    .await
}

async fn approve_with_current_assets(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
    revision: u64,
) -> TestResult {
    let original = std::fs::read(context.catalog)?;
    let mut changed: serde_json::Value = serde_json::from_slice(&original)?;
    changed["entries"][0]["identity"]["version"] = json!("operator-identity-changed");
    std::fs::write(context.catalog, serde_json::to_vec(&changed)?)?;
    let denied = board
        .approve_delivery_authenticated(
            &serde_json::from_value(json!({"cardId":card,
        "expectedRevision":revision}))?,
            actor.subject,
            actor.session,
        )
        .await
        .expect_err("changed asset identity must refuse delivery");
    assert!(
        denied
            .message
            .contains("Assurance inputs or validator identity changed"),
        "{}",
        denied.message
    );
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM workflow_board_delivery_receipts WHERE card_id=?1",
                [card.as_str()],
                |r| r.get::<_, u64>(0)
            )?,
            0
        );
    }
    std::fs::write(context.catalog, original)?;
    let current = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let accepted = board
        .approve_delivery_authenticated(
            &serde_json::from_value(json!({"cardId":card,
        "expectedRevision":current.summary.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(accepted.delivery_approval.approved_by, actor.subject);
    assert_eq!(
        serde_json::to_value(accepted.delivery_status)?,
        json!("shipped")
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let metadata:String=conn.query_row("SELECT metadata_json FROM workflow_board_approvals WHERE card_id=?1 AND gate='delivery' AND status='valid'",[card.as_str()],|r|r.get(0))?;
    let metadata: serde_json::Value = serde_json::from_str(&metadata)?;
    let proofs = metadata["componentAssuranceSet"]["members"]
        .as_array()
        .map_or_else(
            || vec![&metadata["componentAssurance"]],
            |members| members.iter().collect(),
        );
    for proof in proofs {
        for field in ["bindingDigest", "claimId", "receiptDigest", "methodEpoch"] {
            assert!(
                proof[field].as_str().is_some_and(|v| !v.is_empty()),
                "{field}"
            );
        }
        let receipt =
            legion_persistence::workflow_board_repo::cli_component_assurance::get_receipt(
                &conn,
                proof["claimId"].as_str().ok_or("claim")?,
            )?
            .ok_or("settled receipt")?;
        assert_eq!(json!(receipt.receipt_digest), proof["receiptDigest"]);
        assert_eq!(
            json!(receipt.input.subject.method_epoch),
            proof["methodEpoch"]
        );
    }
    Ok(())
}
