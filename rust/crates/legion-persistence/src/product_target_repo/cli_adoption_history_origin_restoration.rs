use super::{Connection, HistoricalRow, Kind, Result, invalid};
use legion_contracts::workflow_board::{
    WorkflowBoardCliOriginalSourceRestorationReceipt as Receipt,
    WorkflowBoardCliTitleSourceReviewReceipt as Review,
};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    receipt: Receipt,
    source_review: Review,
}
pub(super) fn validate_receipt(
    row: &HistoricalRow,
    receipt: &Receipt,
    review: &Review,
) -> Result<()> {
    if receipt.input.subject.card_id.as_str() != row.card_id
        || receipt.input.subject.project_id.as_str() != row.source_project_id
    {
        return Err(invalid("Original restoration archive identity is foreign"));
    }
    let mut genesis = row.clone();
    genesis.kind = Kind::SourceRevisionReview;
    genesis.record_id.clone_from(&review.input.command_id);
    super::source_review::validate(&genesis, &serde_json::to_string(review)?)?;
    crate::workflow_board_repo::cli_original_source_restoration::validate_historical_receipt(
        receipt, review,
    )
    .map_err(|_| invalid("Original restoration differs from exact accepted genesis review"))
}
pub(super) fn validate(row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::OriginalSourceRestoration {
        return Ok(());
    }
    let envelope: Envelope = serde_json::from_str(raw)?;
    if envelope.receipt.input.command_id != row.record_id {
        return Err(invalid("Original restoration command identity differs"));
    }
    validate_receipt(row, &envelope.receipt, &envelope.source_review)
}
pub(super) fn validate_capture(conn: &Connection, row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::OriginalSourceRestoration {
        return Ok(());
    }
    validate(row, raw)?;
    let envelope: Envelope = serde_json::from_str(raw)?;
    let stored =
        crate::workflow_board_repo::cli_original_source_restoration::get(conn, &row.record_id)
            .map_err(|_| invalid("Original restoration custody is invalid"))?
            .ok_or_else(|| invalid("Original restoration custody is missing"))?;
    let raw_review: String = conn.query_row(
        "SELECT receipt_json FROM workflow_board_cli_source_reviews WHERE command_id=?1",
        [&envelope.source_review.input.command_id],
        |r| r.get(0),
    )?;
    let review: Review = serde_json::from_str(&raw_review)?;
    if stored != envelope.receipt || review != envelope.source_review {
        return Err(invalid(
            "Original restoration differs from immutable native custody",
        ));
    }
    Ok(())
}

pub(super) fn receipt_identity(row: &HistoricalRow, raw: &str) -> Result<Option<Receipt>> {
    match row.kind {
        Kind::OriginalSourceRestoration => Ok(Some(serde_json::from_str::<Envelope>(raw)?.receipt)),
        Kind::SourceRevisionReturn => {
            let value: serde_json::Value = serde_json::from_str(raw)?;
            value
                .get("originalSourceRestoration")
                .map(|r| serde_json::from_value(r.clone()))
                .transpose()
                .map_err(Into::into)
        }
        _ => Ok(None),
    }
}
