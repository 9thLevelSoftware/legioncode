use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportProvenance, WorkflowBoardRequestError,
};
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use rusqlite::Connection;

use crate::workflow_board_cli_render::render_imported_card_json;
use crate::workflow_board_journal::{
    JournaledWriteSpec, finalize_staged_files, remove_confined_staging_file,
    stage_and_write_temp_files,
};
use crate::workflow_board_render::{parse_stored_spec_fields, render_card_json};
use crate::workflow_board_types::internal;

pub(super) fn commit(
    conn: &Connection,
    card_dir: &Path,
    now: &str,
    notify: &impl Fn(&str),
    operation: impl FnOnce(&Connection) -> Result<CardExecutionDetail, WorkflowBoardRequestError>,
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| internal(error.to_string()))?;
    let updated = operation(&tx)?;
    let card = &updated.planning.card_detail.card;
    let fields = parse_stored_spec_fields(&card.spec_json);
    let rendered = match card
        .import_provenance_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<WorkflowBoardCliImportProvenance>(raw).ok())
    {
        Some(provenance) => render_imported_card_json(card, &fields, &provenance)?,
        None => render_card_json(card, &fields)?,
    };
    let writes = [JournaledWriteSpec {
        key: "card.json".into(),
        expected_digest: legion_workflows::sha256_prefixed(rendered.as_bytes()),
        bytes: rendered.into_bytes(),
        revision: Some(card.revision),
    }];
    let staged = stage_and_write_temp_files(&tx, &card.card_id, card_dir, &writes, now)?;
    if let Err(error) = tx.commit() {
        for entry in &staged {
            remove_confined_staging_file(card_dir, &entry.journal_id, &entry.staging_path);
        }
        return Err(internal(error.to_string()));
    }
    if let Err(error) = finalize_staged_files(conn, &staged, now) {
        notify(&card.project_id);
        return Err(error);
    }
    Ok(updated)
}
