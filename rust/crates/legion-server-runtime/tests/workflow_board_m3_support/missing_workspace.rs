use super::*;
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::WorkflowCardDetail;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::json;

pub(super) async fn prove() -> TestResult {
    let (tmp, orch, board, _) = setup_m2_board()?;
    let command = vec![
        "git".to_owned(),
        "status".to_owned(),
        "--porcelain".to_owned(),
    ];
    let mut first = m3_task("first", vec!["first.txt"], vec![], &[]);
    first.verification_commands = Some(vec![command.clone()]);
    let (card, revision) = Box::pin(setup_approved_m3_card(&board,
        Some(WorkspaceStrategy::Worktree { base_ref: "HEAD".into(), branch: None,
            start_from_origin: None, repositories: None }),
        vec![first, m3_task("next", vec!["next.txt"], vec![], &["first"])],
        vec![serde_json::from_value(json!({"id":"retained-check","ownerTaskId":"first","argv":command}))?],
        vec![serde_json::from_value(json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect the actual result"}))?],
    )).await?;
    let started = board
        .start_stage(&serde_json::from_value(json!({"cardId":card,
        "expectedRevision":revision,"stage":"execute","taskId":"first"}))?)
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute("UPDATE orchestration_v2_projection_runs SET status='completed',completed_at='2026-11-29T00:00:00Z' WHERE thread_id IN(SELECT thread_id FROM workflow_board_stage_runs WHERE id=?1)",[started.stage_run_id.as_str()])?;
        conn.execute("UPDATE orchestration_v2_effect_outbox SET status='succeeded' WHERE thread_id IN(SELECT thread_id FROM workflow_board_stage_runs WHERE id=?1)",[started.stage_run_id.as_str()])?;
    }
    board
        .complete_task_from_stage(
            card.as_str(),
            started.stage_run_id.as_str(),
            "first",
            "completed",
            None,
        )
        .await?;
    let before = board
        .run_planned_check(card.as_str(), "retained-check", None)
        .await?;
    assert_eq!(before.check_receipts.len(), 1);
    let root = before
        .stage_runs
        .iter()
        .find(|run| run.id == started.stage_run_id)
        .and_then(|run| run.worktree_path.as_ref())
        .ok_or("bound worktree")?;
    let worktree = Path::new(root).canonicalize()?;
    let fixture = tmp.path().canonicalize()?;
    assert!(
        worktree.starts_with(&fixture),
        "Only the owned temporary worktree may move"
    );
    let moved = worktree.with_file_name("retained-missing-worktree");
    assert!(!moved.exists());
    fs::rename(&worktree, &moved)?;
    let history = serde_json::to_value((
        &before.stage_runs,
        &before.task_executions,
        &before.check_receipts,
        &before.spec_approval,
        &before.plan_approval,
    ))?;
    let initial_effects = effects(&orch)?;
    drop(before);
    drop(board);
    drop(orch);
    let (orch, board) = workflow_board_m2_support::reopen_m2_board(tmp.path())?;
    let project = ProjectId::new("proj-board-1")?;
    assert!(
        board
            .get_board_snapshot(&project)?
            .cards
            .iter()
            .any(|row| row.card_id == card)
    );
    let input = WorkflowBoardGetCardInput {
        card_id: card.clone(),
        project_id: Some(project),
    };
    let detail = board
        .get_card_detail(&input)
        .expect("Absent worktree must expose durable history with a source gap");
    assert_history(&detail, &history)?;
    Box::pin(assert_refused(&board, &detail)).await?;
    assert_eq!(effects(&orch)?, initial_effects);
    assert!(
        !worktree.exists(),
        "A read or refused activation must not recreate the missing checkout"
    );
    assert_eq!(
        board.get_card_detail(&input)?.summary.revision,
        detail.summary.revision
    );
    if let Some(manifest) = std::env::var_os("LEGION_REALIGNMENT_WORKSPACE_GAP_CLIENT_SEED") {
        retain_client_seed(tmp, &detail, Path::new(&manifest))?;
    }
    Ok(())
}

fn retain_client_seed(
    temp: tempfile::TempDir,
    detail: &WorkflowCardDetail,
    manifest: &Path,
) -> TestResult {
    if !manifest.is_absolute() {
        return Err("The client seed manifest requires an absolute new path".into());
    }
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        file,
        &json!({
            "home": temp.path(),
            "projectId": detail.summary.project_id,
            "cardId": detail.summary.card_id,
            "title": detail.summary.title,
            "revision": detail.summary.revision,
            "checkId": detail.check_receipts.first().map(|receipt| &receipt.check_id),
            "workspaceGap": detail.recovery_state.as_ref().and_then(|state| state.workspace_gap.as_ref()),
        }),
    )?;
    let _ = temp.keep();
    Ok(())
}

fn effects(
    orch: &legion_orchestrator::Orchestrator,
) -> Result<(u64, u64, u64), Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "lock")?;
    Ok(conn.query_row("SELECT (SELECT COUNT(*) FROM orchestration_v2_effect_outbox WHERE effect_type='provider-turn.start'),(SELECT COUNT(*) FROM workflow_board_check_receipts),(SELECT COUNT(*) FROM workflow_board_delivery_receipts)",[],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?)
}

fn assert_history(detail: &WorkflowCardDetail, history: &serde_json::Value) -> TestResult {
    assert_eq!(
        serde_json::to_value((
            &detail.stage_runs,
            &detail.task_executions,
            &detail.check_receipts,
            &detail.spec_approval,
            &detail.plan_approval
        ))?,
        *history
    );
    let recovery = detail
        .recovery_state
        .as_ref()
        .ok_or("recovery projection")?;
    assert!(recovery.requires_reconciliation);
    assert!(
        recovery
            .workspace_gap
            .as_deref()
            .is_some_and(|message| message.contains("workspace is missing"))
    );
    assert_eq!(recovery.external_edits, []);
    assert!(detail.ship_readiness.as_ref().is_some_and(|ship| {
        !ship.ready
            && ship
                .blockers
                .iter()
                .any(|blocker| blocker.message.contains("workspace is missing"))
    }));
    assert!(
        detail
            .summary
            .blocker_summary
            .as_deref()
            .is_some_and(|text| text.contains("workspace is missing"))
    );
    Ok(())
}

async fn assert_refused(
    board: &ProjectWorkflowBoardService,
    detail: &WorkflowCardDetail,
) -> TestResult {
    assert!(
        board
            .start_stage(&serde_json::from_value(
                json!({"cardId":detail.summary.card_id,
        "expectedRevision":detail.summary.revision,"stage":"execute","taskId":"next"})
            )?)
            .await
            .is_err()
    );
    assert!(
        board
            .run_planned_check(detail.summary.card_id.as_str(), "retained-check", None)
            .await
            .is_err()
    );
    assert!(
        board
            .approve_delivery(
                &serde_json::from_value(json!({"cardId":detail.summary.card_id,
        "expectedRevision":detail.summary.revision}))?,
                "client"
            )
            .await
            .is_err()
    );
    Ok(())
}
