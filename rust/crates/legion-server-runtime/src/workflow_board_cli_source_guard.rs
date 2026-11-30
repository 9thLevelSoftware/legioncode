use legion_contracts::workflow_board::{
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
};
use rusqlite::Connection;
use std::path::Path;

pub(crate) fn require_current(
    conn: &Connection,
    card: &str,
    workspace: &Path,
) -> Result<(), Error> {
    let Some(import) = legion_persistence::workflow_board_repo::get_cli_import_by_card(conn, card)
        .map_err(crate::workflow_board_types::map_repo_err)?
    else {
        return Ok(());
    };
    let provenance: serde_json::Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| conflict("CLI adoption provenance cannot be read"))?;
    let Some(adoption) = provenance.get("adoption") else {
        return Ok(());
    };
    let capture = provenance
        .get("sourceInputManifest")
        .ok_or_else(|| conflict("Adopted CLI source has no complete capture"))?;
    if !adoption.is_object()
        || adoption
            .get("sourceDigest")
            .and_then(serde_json::Value::as_str)
            != Some(import.source_digest.as_str())
        || capture
            .get("captureVersion")
            .and_then(serde_json::Value::as_u64)
            != Some(u64::from(
                crate::workflow_board_cli_scan::SOURCE_CAPTURE_VERSION,
            ))
        || capture
            .get("sourceDigest")
            .and_then(serde_json::Value::as_str)
            != Some(import.source_digest.as_str())
    {
        return Err(conflict(
            "Adopted CLI source capture no longer matches its saved authority",
        ));
    }
    crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
        conn, card, workspace,
    )
}
fn conflict(message: &str) -> Error {
    Error::new(
        Code::ContractConflict,
        format!(
            "{message}; preview and reconcile the source or select a verified isolated worktree"
        ),
    )
}

pub(crate) fn require_spec_ready(
    conn: &Connection,
    root: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<(), Error> {
    require_current(conn, &card.card_id, root)?;
    crate::workflow_board_preparation::require_spec_ready(conn, root, card)
}
pub(crate) fn require_plan_ready(
    conn: &Connection,
    root: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<(), Error> {
    require_current(conn, &card.card_id, root)?;
    crate::workflow_board_preparation::require_plan_ready(conn, root, card)
}

pub(crate) fn with_current<T>(
    conn: &Connection,
    card: &str,
    workspace: &Path,
    commit: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    require_current(&tx, card, workspace)?;
    let value = commit(&tx)?;
    require_current(&tx, card, workspace)?;
    tx.commit()
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    Ok(value)
}
