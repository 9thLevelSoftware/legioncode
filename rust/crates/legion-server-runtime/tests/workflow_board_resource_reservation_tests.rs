#![forbid(unsafe_code)]
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;
use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::{
    WorkflowBoardGetCardInput, WorkflowBoardRequestErrorCode, WorkflowBoardStageRunStatus,
};
use legion_orchestrator::{Orchestrator, outbox::OutboxWorkerOptions};
use legion_server_runtime::{ProjectWorkflowBoardService, RuntimeOutboxExecutor};
use serde_json::json;
use std::{path::Path, sync::Arc};
use workflow_board_m2_support::{TestResult, replay_model, setup_m2_board};

#[tokio::test]
async fn exact_resources_block_distinct_projects_until_native_settlement_and_retry_fresh()
-> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    for project in ["resource-two", "resource-three"] {
        add_project(&orch, Path::new(&root), &temp.path().join(project), project)?;
    }
    let a = Box::pin(approved_card(&board, "proj-board-1", "tenant-schema")).await?;
    let b = Box::pin(approved_card(&board, "resource-two", "tenant-schema")).await?;
    let c = Box::pin(approved_card(
        &board,
        "resource-three",
        "independent-schema",
    ))
    .await?;
    let d = Box::pin(approved_card(&board, "proj-board-1", "tenant-schema")).await?;
    let first = board.start_stage(&launch(&board, &a)?).await?;
    let replay = board.start_stage(&launch(&board, &a)?).await?;
    assert_eq!(replay.stage_run_id, first.stage_run_id);
    assert_reserved(&orch, first.stage_run_id.as_str(), 1)?;
    assert_conflict(&board, &b).await?;
    assert_no_claim(&orch, &b)?;
    let independent = board.start_stage(&launch(&board, &c)?).await?;
    assert_ne!(
        checkout(&orch, &a, first.stage_run_id.as_str())?,
        checkout(&orch, &c, independent.stage_run_id.as_str())?
    );
    assert_reserved(&orch, independent.stage_run_id.as_str(), 1)?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(Arc::clone(&orch)),
        OutboxWorkerOptions {
            worker_id: "resource-reservations".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    edit_owned_output(&orch, &a, first.stage_run_id.as_str())?;
    edit_owned_output(&orch, &c, independent.stage_run_id.as_str())?;
    worker.drain().await?;
    board.process_settled_turns().await;
    assert_completed(&board, &a, first.stage_run_id.as_str())?;
    assert_completed(&board, &c, independent.stage_run_id.as_str())?;
    let second = board.start_stage(&launch(&board, &b)?).await?;
    assert_ne!(
        checkout(&orch, &a, first.stage_run_id.as_str())?,
        checkout(&orch, &b, second.stage_run_id.as_str())?
    );
    board
        .complete_task_from_stage(
            b.as_str(),
            second.stage_run_id.as_str(),
            "work",
            "failed",
            Some("Controlled failure before queued provider launch settles"),
        )
        .await?;
    assert_conflict(&board, &d).await?;
    assert_no_claim(&orch, &d)?;
    worker.drain().await?;
    board.process_settled_turns().await;
    let next = board.start_stage(&launch(&board, &d)?).await?;
    edit_owned_output(&orch, &d, next.stage_run_id.as_str())?;
    let current = board.get_card_detail(&get(&b))?;
    board.retry_step(&serde_json::from_value(json!({"cardId":b,"expectedRevision":current.summary.revision,"stepKind":"task","targetId":"work"}))?).await?;
    assert_conflict(&board, &b).await?;
    worker.drain().await?;
    board.process_settled_turns().await;
    assert_completed(&board, &d, next.stage_run_id.as_str())?;
    let retry = board.start_stage(&launch(&board, &b)?).await?;
    assert_ne!(retry.stage_run_id, second.stage_run_id);
    assert_reserved(&orch, retry.stage_run_id.as_str(), 1)?;
    let observed = board.get_card_detail(&get(&b))?;
    let attempt = observed
        .stage_runs
        .iter()
        .find(|row| row.id == retry.stage_run_id)
        .ok_or("retry stage missing")?;
    assert_eq!(attempt.attempt, Some(2));
    edit_owned_output(&orch, &b, retry.stage_run_id.as_str())?;
    worker.drain().await?;
    board.process_settled_turns().await;
    assert_completed(&board, &b, retry.stage_run_id.as_str())?;
    Ok(())
}

#[tokio::test]
async fn paused_native_attempt_keeps_its_durable_resource_reservation() -> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    add_project(
        &orch,
        Path::new(&root),
        &temp.path().join("paused-competitor"),
        "paused-competitor",
    )?;
    let owner = Box::pin(approved_card(&board, "proj-board-1", "tenant-schema")).await?;
    let competitor = Box::pin(approved_card(&board, "paused-competitor", "tenant-schema")).await?;
    let started = board.start_stage(&launch(&board, &owner)?).await?;
    let paused=board.pause_card(&serde_json::from_value(json!({"cardId":owner,"expectedRevision":started.revision,"reason":"Keep exclusive schema while operator inspects"}))?).await?;
    let stage = paused
        .card
        .stage_runs
        .iter()
        .find(|row| row.id == started.stage_run_id)
        .ok_or("paused owner stage missing")?;
    assert_eq!(stage.status, WorkflowBoardStageRunStatus::Paused);
    assert_conflict(&board, &competitor).await?;
    assert_no_claim(&orch, &competitor)?;
    let path =
        legion_persistence::paths::ServerDerivedPaths::derive(temp.path(), false, true).db_path;
    let cold =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let rows: i64 = cold.query_row(
        "SELECT COUNT(*) FROM workflow_board_stage_resource_reservations WHERE stage_run_id=?1",
        [started.stage_run_id.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(rows, 1);
    Ok(())
}

#[tokio::test]
async fn unresolved_release_check_fences_manual_execute_in_its_checkout() -> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    let other_root = temp.path().join("independent-checkout");
    add_project(&orch, Path::new(&root), &other_root, "independent-checkout")?;
    let blocked = Box::pin(approved_card(&board, "proj-board-1", "protected-schema")).await?;
    let independent = Box::pin(approved_card(
        &board,
        "independent-checkout",
        "other-schema",
    ))
    .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
        let physical = Path::new(&root).canonicalize()?;
        let checkout = legion_persistence::worktree_lookup::normalize_project_path_for_comparison(
            physical.to_str().ok_or("invalid fixture checkout")?,
        );
        let digest = legion_workflows::sha256_prefixed(checkout.as_bytes());
        conn.execute(
            "INSERT INTO product_release_native_checks VALUES
             ('proj-board-1','candidate','criterion','interrupted','request',?1,'claimed','{}')",
            [&digest],
        )?;
    }
    let error = board
        .start_stage(&launch(&board, &blocked)?)
        .await
        .expect_err("a durable release Check claim must fence manual Execute");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert_no_claim(&orch, &blocked)?;
    board.start_stage(&launch(&board, &independent)?).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
        conn.execute(
            "UPDATE product_release_native_checks SET phase='settled' WHERE command_id='interrupted'",
            [],
        )?;
    }
    board.start_stage(&launch(&board, &blocked)?).await?;
    Ok(())
}

fn add_project(orch: &Orchestrator, source: &Path, root: &Path, id: &str) -> TestResult {
    let output = std::process::Command::new("git")
        .args(["clone", "--local", "--no-hardlinks"])
        .arg(source)
        .arg(root)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
    legion_persistence::project_store::create_project(
        &*conn,
        &legion_persistence::project_store::CreateProjectInput::new(
            root.to_string_lossy().as_ref(),
        )
        .with_project_id(id)
        .with_title(id),
    )?;
    Ok(())
}
async fn approved_card(
    board: &ProjectWorkflowBoardService,
    project: &str,
    key: &str,
) -> Result<WorkflowCardId, Box<dyn std::error::Error>> {
    let created=board.create_card(&serde_json::from_value(json!({"projectId":project,"title":"Reserved resource task","brief":"Update one owned output","sourceType":"idea","assistanceMode":"direct","wireframesEnabled":false,"modelSelection":replay_model(),"runtimeMode":"full-access","workspaceStrategy":{"type":"root"}}))?)?;
    let card = created.summary.card_id;
    let spec=board.update_spec(&serde_json::from_value(json!({"cardId":card,"expectedRevision":created.summary.revision,"acceptanceCriteria":[{"id":"AC-01","text":"The owned output is reviewed"}]}))?).await?;
    let approved=board.approve_spec(&serde_json::from_value(json!({"cardId":card,"expectedRevision":spec.revision,"expectedDigest":spec.spec_digest}))?,"client").await?;
    let lenses = [
        "functional",
        "architecture",
        "quality",
        "infrastructure",
        "delivery",
    ]
    .map(|lens| json!({"lens":lens,"applicable":true,"summary":"Bounded local native fixture"}));
    let mut all = vec![json!({"lens":"ux","applicable":false,"reason":"No UI"})];
    all.extend(lenses);
    let plan=board.update_plan(&serde_json::from_value(json!({"cardId":card,"expectedRevision":approved.revision,"strategy":"outcomes","granularity":"balanced","lenses":all,"alternatives":[{"id":"small","title":"Small","summary":"One owned output","tradeoffs":"Minimal scope"},{"id":"large","title":"Large","summary":"Broad redesign","tradeoffs":"Unnecessary scope"}],"selectedAlternativeId":"small","selectionRationale":"One output suffices","tasks":[{"taskId":"work","title":"Review owned output","filesAllowed":["work.txt"],"filesForbidden":[],"testingMethod":"existing-checks"}],"acMappings":[{"criterionId":"AC-01","method":"manual","procedure":"Review the output"}],"exclusiveResources":[{"taskId":"work","kind":"sharedSchema","key":key}]}))?).await?;
    board.approve_plan(&serde_json::from_value(json!({"cardId":card,"expectedRevision":plan.revision,"expectedPlanDigest":plan.plan_digest}))?,"client").await?;
    Ok(card)
}
fn get(card: &WorkflowCardId) -> WorkflowBoardGetCardInput {
    WorkflowBoardGetCardInput {
        card_id: card.clone(),
        project_id: None,
    }
}
/// Stands in for the agent, whose Replay turn never edits files.
fn edit_owned_output(orch: &Orchestrator, card: &WorkflowCardId, stage: &str) -> TestResult {
    let output = Path::new(&checkout(orch, card, stage)?).join("work.txt");
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, stage)?;
    Ok(())
}
fn checkout(
    orch: &Orchestrator,
    card: &WorkflowCardId,
    stage: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
    Ok(conn.query_row("SELECT COALESCE(s.worktree_path,p.workspace_root) FROM workflow_board_stage_runs s JOIN workflow_board_cards c ON c.card_id=s.card_id JOIN projection_projects p ON p.project_id=c.project_id WHERE s.id=?1 AND s.card_id=?2",rusqlite::params![stage,card.as_str()],|row|row.get(0))?)
}
fn launch(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardStartStageInput,
    Box<dyn std::error::Error>,
> {
    Ok(serde_json::from_value(
        json!({"cardId":card,"expectedRevision":board.get_card_detail(&get(card))?.summary.revision,"stage":"execute","taskId":"work"}),
    )?)
}
async fn assert_conflict(board: &ProjectWorkflowBoardService, card: &WorkflowCardId) -> TestResult {
    let error = board
        .start_stage(&launch(board, card)?)
        .await
        .expect_err("exact shared resource must fence distinct checkouts");
    assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
    assert!(
        error.message.starts_with(
            "Exclusive workflow resource sharedSchema/tenant-schema is reserved by card"
        ),
        "{error}"
    );
    Ok(())
}
fn assert_no_claim(orch: &Orchestrator, card: &WorkflowCardId) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
    let stages: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND stage='execute'",
        [card.as_str()],
        |row| row.get(0),
    )?;
    let claims:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_stage_resource_reservations r JOIN workflow_board_stage_runs s ON s.id=r.stage_run_id WHERE s.card_id=?1",[card.as_str()],|row|row.get(0))?;
    assert_eq!((stages, claims), (0, 0));
    Ok(())
}
fn assert_reserved(orch: &Orchestrator, stage: &str, expected: i64) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_stage_resource_reservations WHERE stage_run_id=?1",
        [stage],
        |row| row.get(0),
    )?;
    assert_eq!(count, expected);
    Ok(())
}
fn assert_completed(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    stage: &str,
) -> TestResult {
    let detail = board.get_card_detail(&get(card))?;
    let run = detail
        .stage_runs
        .iter()
        .find(|row| row.id.as_str() == stage)
        .ok_or("stage missing")?;
    assert_eq!(
        run.status,
        WorkflowBoardStageRunStatus::Completed,
        "{run:?}"
    );
    Ok(())
}
