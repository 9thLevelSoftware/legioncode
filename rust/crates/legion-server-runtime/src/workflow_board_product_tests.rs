use std::sync::Arc;

use legion_contracts::ids::{EnvironmentId, ProjectId};
use legion_contracts::workflow_board::WorkflowBoardCreateCardInput;
use legion_contracts::workflow_board::product::{
    ProductTargetAction, ProductTargetCommandInput, ProductTargetErrorCode,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::sqlite::SqliteStore;
use serde_json::json;

use super::ProjectWorkflowBoardService;
use crate::workflow_board_locks::acquire_project_dispatch;
#[path = "workflow_board_product_dependency_tests.rs"]
mod decision_dependencies;

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

fn setup_board() -> TestResult<(
    tempfile::TempDir,
    Arc<Orchestrator>,
    ProjectWorkflowBoardService,
)> {
    let temp = tempfile::tempdir()?;
    let workspace = temp.path().join("workspace");
    std::fs::create_dir(&workspace)?;
    let store = SqliteStore::open_in_memory()?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(workspace.to_string_lossy().as_ref()).with_project_id("project"),
    )?;
    let orchestrator = Arc::new(Orchestrator::from_sqlite_store(store));
    let board = ProjectWorkflowBoardService::new(
        Arc::clone(&orchestrator),
        temp.path().join("worktrees"),
        None,
        EnvironmentId::new("env-product")?,
        None,
    );
    Ok((temp, orchestrator, board))
}

#[tokio::test]
async fn product_acceptance_and_links_wait_for_project_dispatch() -> TestResult<()> {
    let (_temp, orchestrator, board) = setup_board()?;
    let input = |command_id: &str, expected_revision, action| ProductTargetCommandInput {
        project_id: ProjectId::new("project").expect("valid fixture project"),
        command_id: command_id.to_owned(),
        expected_revision,
        expected_baseline_id: None,
        action,
    };
    let target = serde_json::from_value(json!({
        "title": "Local planner", "purpose": "Plan offline", "users": ["Operators"],
        "outcomes": ["Save plans"], "constraints": [], "exclusions": [], "finishConditions": ["Plans reload"],
        "capabilities": [{"id": "save", "title": "Save plans", "outcome": "Plans persist"}],
        "journeys": [{"id": "save-plan", "title": "Save a plan", "actor": "Operator", "trigger": "New plan", "steps": ["Save"], "successfulOutcome": "Plan reloads", "failurePaths": ["Retry"], "capabilityIds": ["save"]}],
        "requirements": [{"id": "persist", "capabilityId": "save", "statement": "Persist plans", "expectedObservation": "Plan survives reload"}],
    }))?;
    let card = board.create_card(&serde_json::from_value::<WorkflowBoardCreateCardInput>(
        json!({
            "projectId": "project", "title": "Store plans", "brief": "Save plans offline",
            "modelSelection": {"instanceId": "devReplay", "model": "dev-replay"},
        }),
    )?)?;
    let first_dispatch = acquire_project_dispatch(&orchestrator, "project").await;
    let second_dispatch = acquire_project_dispatch(&orchestrator, "project").await;
    let saved = board.apply_product_target_command(
        "reviewer",
        "session",
        input("draft", 0, ProductTargetAction::SaveDraft { target }),
    )?;
    let baseline = saved.draft.ok_or("missing draft")?;
    let submitted = board.apply_product_target_command(
        "reviewer",
        "session",
        input(
            "submit",
            saved.revision,
            ProductTargetAction::SubmitDraft {
                baseline_id: baseline.baseline_id.clone(),
            },
        ),
    )?;
    let accept = input(
        "accept",
        submitted.revision,
        ProductTargetAction::AcceptBaseline {
            baseline_id: baseline.baseline_id.clone(),
            digest: baseline.digest,
        },
    );
    let link = ProductTargetAction::LinkCard {
        card_id: card.summary.card_id.as_str().to_owned(),
        capability_ids: vec!["save".to_owned()],
    };
    for request in [
        accept.clone(),
        input("link", submitted.revision, link.clone()),
    ] {
        let error = board
            .apply_product_target_command("reviewer", "session", request)
            .expect_err("dispatch must fence accepted intent and links");
        assert_eq!(error.code, ProductTargetErrorCode::InvalidTransition);
        assert!(error.message.contains("dispatch"));
    }
    drop(first_dispatch);
    assert!(
        board
            .apply_product_target_command("reviewer", "session", accept.clone())
            .is_err()
    );
    drop(second_dispatch);
    let accepted = board.apply_product_target_command("reviewer", "session", accept)?;
    let mut link_input = input("link", accepted.revision, link);
    link_input.expected_baseline_id = Some(baseline.baseline_id);
    let linked = board.apply_product_target_command("reviewer", "session", link_input)?;
    assert_eq!(linked.coverage[0].card_ids, [card.summary.card_id.as_str()]);
    Ok(())
}
