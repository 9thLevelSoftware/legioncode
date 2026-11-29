use crate::workflow_board_locks::{ProjectDispatchGuard, try_acquire_product_edit};
use crate::workflow_board_types::map_repo_err;
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::{product_governance, types::CardRow};
use rusqlite::Connection;
use std::sync::Arc;
use tokio::sync::OwnedRwLockWriteGuard;

pub(crate) fn admit(
    orchestrator: &Arc<Orchestrator>,
    conn: &Connection,
    card: &CardRow,
    authority_changed: bool,
) -> Result<Option<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>>, Error> {
    if !authority_changed
        || !product_governance::is_requirement_decision_source(conn, &card.card_id)
            .map_err(map_repo_err)?
    {
        return Ok(None);
    }
    try_acquire_product_edit(orchestrator, &card.project_id).map(Some).map_err(|()| Error::new(Code::InvalidStageTransition,"Another card's Execute dispatch is starting. Retry this governing requirement decision after dispatch finishes."))
}
