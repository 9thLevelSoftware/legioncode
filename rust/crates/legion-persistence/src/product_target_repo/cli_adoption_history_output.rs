use super::{Connection, HistoricalRow, Kind, Result, invalid};
use crate::workflow_board_repo::{cli_verification_output, planned_check_claims};
use legion_contracts::workflow_board::VerificationOutputReceipt;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HistoricalOutput {
    pub(super) receipt: VerificationOutputReceipt,
    pub(super) ended_claim: planned_check_claims::Record,
}

pub(super) fn validate(row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::VerificationOutputReceipt {
        return Ok(());
    }
    let payload: HistoricalOutput = serde_json::from_str(raw)?;
    cli_verification_output::validate_historical_receipt(&payload.receipt, &payload.ended_claim)
        .map_err(|_| invalid("Invalid passive verification output receipt or ended ancestry"))?;
    if payload.receipt.input.receipt_id != row.record_id
        || payload.receipt.input.source.card_id != row.card_id
        || payload.receipt.input.source.project_id != row.source_project_id
    {
        return Err(invalid(
            "Passive verification output scope differs from its original record identity",
        ));
    }
    Ok(())
}

pub(super) fn validate_capture(conn: &Connection, row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::VerificationOutputReceipt {
        return Ok(());
    }
    validate(row, raw)?;
    let payload: HistoricalOutput = serde_json::from_str(raw)?;
    let receipt = cli_verification_output::read(conn, &row.record_id)
        .map_err(|_| invalid("Original native verification output receipt is unavailable"))?
        .ok_or_else(|| invalid("Original native verification output receipt is missing"))?;
    if receipt != payload.receipt {
        return Err(invalid(
            "Native verification output receipt differs from archive capture",
        ));
    }
    Ok(())
}
