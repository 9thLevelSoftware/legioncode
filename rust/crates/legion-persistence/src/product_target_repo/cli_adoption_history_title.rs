use super::{Connection, HistoricalRow, Kind, Result, invalid};
use crate::workflow_board_repo::cli_source_reconciliation;
use legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt as Receipt;

fn text(value: &str, max: usize) -> bool {
    !value.is_empty() && value.trim() == value && value.len() <= max
}
pub(super) fn validate(row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceTitleReconciliation {
        return Ok(());
    }
    let receipt: Receipt = serde_json::from_str(raw)?;
    let subject = &receipt.subject;
    if receipt.command_id != row.record_id
        || subject.card_id.as_str() != row.card_id
        || subject.project_id.as_str() != row.source_project_id
        || subject.schema_version != 1
        || subject.expected_revision == 0
        || subject.expected_revision.checked_add(1) != Some(receipt.revision)
        || cli_source_reconciliation::subject_digest(subject)
            .map_err(|_| invalid("Title subject cannot be verified"))?
            != subject.subject_digest
        || subject.original_title != subject.current_native_title
        || subject.original_title == subject.proposed_title
        || ![
            &subject.original_title,
            &subject.current_native_title,
            &subject.proposed_title,
        ]
        .iter()
        .all(|title| text(title, 512))
        || !text(&receipt.command_id, 128)
        || !text(&receipt.accepted_by, 512)
        || !text(&subject.source_spec_id, 256)
        || !text(&subject.source_spec_path, 1024)
        || !legion_contracts::workflow_board::is_valid_input_path(&subject.source_spec_path)
        || crate::ownership::parse_iso8601_utc_millis(&receipt.accepted_at).is_none()
        || ![
            &subject.expected_spec_digest,
            &subject.imported_source_digest,
            &subject.current_source_digest,
            &subject.source_spec_digest,
            &subject.subject_digest,
            &receipt.spec_digest,
        ]
        .iter()
        .all(|value| super::digest(value))
        || subject.imported_source_digest == subject.current_source_digest
        || subject.expected_spec_digest == receipt.spec_digest
    {
        return Err(invalid(
            "Invalid passive accepted source-title reconciliation subject or scope",
        ));
    }
    Ok(())
}
pub(super) fn validate_capture(conn: &Connection, row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceTitleReconciliation {
        return Ok(());
    }
    validate(row, raw)?;
    let stored: (String, u64, String) = conn.query_row("SELECT card_id,accepted_revision,receipt_json FROM workflow_board_cli_title_reconciliations WHERE command_id=?1", [&row.record_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let receipt: Receipt = serde_json::from_str(raw)?;
    if stored.0 != row.card_id || stored.1 != receipt.revision || stored.2 != raw {
        return Err(invalid(
            "Accepted source-title history differs from its native immutable row",
        ));
    }
    Ok(())
}
