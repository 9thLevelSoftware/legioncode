use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardDeliveryStatus, WorkflowBoardFixPointer, WorkflowBoardRequestError,
    WorkflowBoardShipBlocker, WorkflowBoardShipBlockerKind, WorkflowBoardStage, WorkflowCardDetail,
};
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use legion_persistence::workflow_board_repo::{list_incomplete_journal_entries, method_catalog};
use rusqlite::Connection;

use crate::workflow_board_types::map_repo_err;

pub(super) fn is_missing(root: &Path) -> bool {
    std::fs::symlink_metadata(root).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

pub(super) fn hydrate(
    conn: &Connection,
    exec: &CardExecutionDetail,
) -> Result<WorkflowCardDetail, WorkflowBoardRequestError> {
    let card = &exec.planning.card_detail.card;
    let journal =
        list_incomplete_journal_entries(conn, Some(&card.card_id)).map_err(map_repo_err)?;
    let mut detail = super::to_card_detail_from_execution(exec, &journal, Vec::new())?;
    let selections = method_catalog::selections(conn, &card.card_id).map_err(map_repo_err)?;
    detail.acceptance_method_selections = (!selections.is_empty()).then_some(selections);
    detail.stage_usage = Some(crate::workflow_board_usage::read(conn, &detail.stage_runs)?);
    let message = "The bound workspace is missing. You can inspect retained history. Restore the workspace at its original path to verify current source.";
    let id = format!("workspace-unavailable-{}", card.card_id);
    detail.summary.blocker_summary = Some(message.to_owned());
    if let Some(recovery) = detail.recovery_state.as_mut() {
        recovery.requires_reconciliation = true;
        recovery.workspace_gap = Some(message.to_owned());
    }
    if let Some(ship) = detail.ship_readiness.as_mut() {
        ship.ready = false;
        ship.status = WorkflowBoardDeliveryStatus::Blocked;
        ship.blockers.push(WorkflowBoardShipBlocker {
            id,
            kind: WorkflowBoardShipBlockerKind::ExternalEdit,
            message: message.to_owned(),
            pointer: WorkflowBoardFixPointer {
                stage: WorkflowBoardStage::Ship,
                tab: "recovery".to_owned(),
                target_id: None,
            },
            blocking: true,
        });
    }
    Ok(detail)
}
