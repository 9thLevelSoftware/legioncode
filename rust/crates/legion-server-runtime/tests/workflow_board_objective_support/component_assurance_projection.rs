use super::{Context, TestResult};
use legion_contracts::{
    ids::{EnvironmentId, WorkflowCardId},
    workflow_board::WorkflowCardDetail,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::json;
use std::sync::Arc;

pub(super) fn prove(
    board: &ProjectWorkflowBoardService,
    card: &WorkflowCardId,
    context: Context<'_>,
) -> TestResult {
    let input = serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card}))?;
    let live = board.get_card_detail(&input)?;
    assert_wire(&live)?;
    let home = context.root.parent().ok_or("fixture home")?;
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(home, false, true);
    let reopened = Arc::new(legion_orchestrator::Orchestrator::from_sqlite_store(
        legion_persistence::sqlite::SqliteStore::open(&paths.db_path)?,
    ));
    let cold = ProjectWorkflowBoardService::new(
        reopened,
        paths.worktrees_dir,
        Some(paths.settings_path),
        EnvironmentId::new("env-board-test")?,
        None,
    )
    .with_component_asset_catalog(context.catalog.to_path_buf());
    let reloaded = cold.get_card_detail(&input)?;
    assert_wire(&reloaded)?;
    assert_eq!(live.ac_mappings, reloaded.ac_mappings);
    assert_eq!(live.plan, reloaded.plan);
    Ok(())
}
fn assert_wire(card: &WorkflowCardDetail) -> TestResult {
    let _: WorkflowCardDetail = serde_json::from_value(serde_json::to_value(card)?)?;
    assert_eq!(card.ac_mappings, []);
    assert_eq!(card.plan.as_ref().ok_or("Plan")?.ac_mappings, []);
    assert_eq!(
        card.acceptance_method_selections
            .as_ref()
            .ok_or("selection")?
            .len(),
        1
    );
    Ok(())
}
