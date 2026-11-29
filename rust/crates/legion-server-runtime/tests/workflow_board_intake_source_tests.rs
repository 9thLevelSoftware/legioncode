#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use legion_contracts::workflow_board::{
    WorkflowBoardGetCardInput, WorkflowBoardIntakeSourceStatus as Status,
};
use serde_json::json;
use support::{TestResult, setup_m2_board};
#[tokio::test]
async fn assessed_automatic_intake_tracks_current_root_bytes_without_mutation() -> TestResult {
    let (temp, orchestrator, board, root) = setup_m2_board()?;
    let root = std::path::Path::new(&root);
    let worktree = temp.path().join("selected-intake-worktree");
    let command = std::process::Command::new("git")
        .current_dir(root)
        .args(["worktree", "add", "--detach"])
        .arg(&worktree)
        .arg("HEAD")
        .output()?;
    assert!(
        command.status.success(),
        "{}",
        String::from_utf8_lossy(&command.stderr)
    );
    std::fs::write(worktree.join("package.json"), b"selected worktree differs")?;
    let bytes = b"{\"name\":\"original-app\"}\n";
    std::fs::write(root.join("package.json"), bytes)?;
    let card=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Assess captured intake","sourceType":"codebase","workspaceStrategy":{"type":"existing_worktree","worktreePath":worktree.to_string_lossy()},"modelSelection":support::replay_model()}))?)?;
    let input: WorkflowBoardGetCardInput =
        serde_json::from_value(json!({"cardId":card.summary.card_id}))?;
    let before = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::workflow_board_repo::get_card_detail(
            &conn,
            card.summary.card_id.as_str(),
        )?
        .card
    };
    let original = board.assess_intake_sources(&input)?;
    let package = original
        .sources
        .iter()
        .find(|r| r.path == "package.json")
        .ok_or("package")?;
    assert_eq!(package.status, Status::Unchanged, "{package:?}");
    assert_eq!(
        package.current_digest.as_ref(),
        Some(&package.captured_digest)
    );
    std::fs::write(root.join("package.json"), b"changed exact bytes")?;
    let changed = board.assess_intake_sources(&input)?;
    assert_eq!(
        changed
            .sources
            .iter()
            .find(|r| r.path == "package.json")
            .ok_or("package")?
            .status,
        Status::Changed
    );
    std::fs::write(root.join("package.json"), bytes)?;
    assert_eq!(package_status(&board, &input)?, Status::Unchanged);
    std::fs::remove_file(root.join("package.json"))?;
    assert_eq!(package_status(&board, &input)?, Status::Missing);
    assert_unavailable_inputs(&board, &input, root)?;
    let wrong = serde_json::from_value(
        json!({"cardId":card.summary.card_id,"projectId":"another-project"}),
    )?;
    assert_eq!(
        board.assess_intake_sources(&wrong).expect_err("scope").code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::CardNotFound
    );
    let after = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::workflow_board_repo::get_card_detail(
            &conn,
            card.summary.card_id.as_str(),
        )?
        .card
    };
    assert_eq!(before, after);
    assert_registry_scope(&orchestrator, &board, &input)?;
    Ok(())
}

fn package_status(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &WorkflowBoardGetCardInput,
) -> Result<Status, Box<dyn std::error::Error>> {
    Ok(board
        .assess_intake_sources(input)?
        .sources
        .iter()
        .find(|r| r.path == "package.json")
        .ok_or("package")?
        .status)
}

fn assert_unavailable_inputs(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &WorkflowBoardGetCardInput,
    root: &std::path::Path,
) -> TestResult {
    std::fs::create_dir(root.join("package.json"))?;
    let directory = board.assess_intake_sources(input)?;
    let row = directory
        .sources
        .iter()
        .find(|r| r.path == "package.json")
        .ok_or("package")?;
    assert_eq!(row.status, Status::Unavailable);
    assert_eq!(row.unavailable_reason,Some(legion_contracts::workflow_board::WorkflowBoardIntakeSourceUnavailableReason::NotRegularFile));
    std::fs::remove_dir(root.join("package.json"))?;
    std::fs::write(root.join("package.json"), vec![b'x'; 1024 * 1024 + 1])?;
    let large = board.assess_intake_sources(input)?;
    let row = large
        .sources
        .iter()
        .find(|r| r.path == "package.json")
        .ok_or("package")?;
    assert_eq!(row.status, Status::Unavailable);
    assert_eq!(row.current_digest, None);
    Ok(())
}

fn assert_registry_scope(
    orchestrator: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &WorkflowBoardGetCardInput,
) -> TestResult {
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE projection_projects SET archived_at='archived' WHERE project_id='proj-board-1'",
            [],
        )?;
    }
    assert_eq!(
        board
            .assess_intake_sources(input)
            .expect_err("archived registry")
            .code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::ProjectNotFound
    );
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET project_id='missing-project' WHERE card_id=?1",
            [input.card_id.as_str()],
        )?;
        legion_persistence::project_store::create_project(
            &*conn,
            &legion_persistence::project_store::CreateProjectInput::new("missing-project")
                .with_project_id("different-project"),
        )?;
    }
    assert_eq!(
        board
            .assess_intake_sources(input)
            .expect_err("must not substitute workspace alias")
            .code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::ProjectNotFound
    );
    Ok(())
}
