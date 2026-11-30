use super::{Connection, HistoricalRow, Kind, Result, invalid};
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReviewDecision as Decision,
    WorkflowBoardCliTitleSourceReviewReceipt as Receipt,
    WorkflowBoardCliTitleTransitionProofStatus as Status,
};
use serde::Serialize;
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::hash(&serde_json::to_vec(value)?))
}
fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max
}
fn validate_receipt(row: &HistoricalRow, receipt: &Receipt) -> Result<()> {
    let input = &receipt.input;
    let proposal = &input.proposal;
    let proof = &proposal.proof;
    let mut unsigned = receipt.clone();
    unsigned.receipt_digest.clear();
    let mut unsigned_proof = proof.clone();
    unsigned_proof.proof_digest.clear();
    if receipt.receipt_digest != hash(&unsigned)?
        || proof.proof_digest != hash(&unsigned_proof)?
        || proposal.proposal_digest
            != crate::workflow_board_repo::cli_source_revision::proposal_digest(proposal)
                .map_err(|_| invalid("Source proposal digest cannot be verified"))?
        || serde_json::to_vec(proposal)?.len() > 32 * 1024
        || proposal.schema_version != "selectedSpecTitle/v1"
        || !text(&proposal.proposal_id, 128)
        || proposal
            .expected_source_epoch
            .as_ref()
            .is_some_and(|epoch| !text(epoch, 128) || *epoch == input.command_id)
        || !text(&input.command_id, 128)
        || !text(&input.reason, 2048)
        || !text(&receipt.reviewed_by, 512)
        || crate::ownership::parse_iso8601_utc_millis(&receipt.reviewed_at).is_none()
        || input.command_id != row.record_id
        || proof.receipt.subject.card_id.as_str() != row.card_id
        || proof.receipt.subject.project_id.as_str() != row.source_project_id
    {
        return Err(invalid(
            "Historical source review commitment or scope differs",
        ));
    }
    validate_proof(proof)?;
    let mut nested = row.clone();
    nested.kind = Kind::SourceTitleReconciliation;
    nested.record_id.clone_from(&proof.receipt.command_id);
    super::title::validate(&nested, &serde_json::to_string(&proof.receipt)?)?;
    match (
        &input.decision,
        &receipt.source_revision,
        &receipt.mapping_receipt_id,
    ) {
        (Decision::Accept, Some(reference), Some(mapping))
            if reference.epoch_id == input.command_id
                && reference.subject_digest == hash(input)?
                && reference.source_digest == proof.current_capture.source_digest
                && *mapping == format!("source-review:{}", input.command_id) =>
        {
            Ok(())
        }
        (Decision::Reject, None, None) => Ok(()),
        _ => Err(invalid(
            "Historical source review disposition has contradictory authority references",
        )),
    }
}
fn validate_proof(
    proof: &legion_contracts::workflow_board::WorkflowBoardCliTitleTransitionPreflight,
) -> Result<()> {
    let title = &proof.receipt.subject;
    let captures = [&proof.original_capture, &proof.current_capture];
    if proof.schema_version != 1
        || proof.status != Status::Proven
        || !proof.blockers.is_empty()
        || proof.card_revision != proof.receipt.revision
        || proof.spec_digest != proof.receipt.spec_digest
        || proof.original_capture.source_digest != title.imported_source_digest
        || proof.current_capture.source_digest != title.current_source_digest
        || proof.reconstructed_source_digest.as_deref()
            != Some(title.imported_source_digest.as_str())
        || proof.reconstructed_spec_digest.as_deref() != Some(proof.original_spec_digest.as_str())
        || proof.captured_part_count == 0
        || proof.captured_part_count > 4096
        || proof.captured_synthetic_part_count > proof.captured_part_count
        || proof.captured_part_count < proof.original_capture.file_count
        || proof.original_spec_digest == title.source_spec_digest
        || captures.iter().any(|capture| {
            capture.capture_version != 1
                || capture.omitted_file_count != 0
                || capture.file_count == 0
                || capture.file_count > 4096
                || !super::digest(&capture.source_digest)
                || !super::digest(&capture.manifest_digest)
        })
        || proof.original_capture.file_count != proof.current_capture.file_count
        || !super::digest(&proof.original_spec_digest)
    {
        return Err(invalid(
            "Historical source review is not a complete exact title proof",
        ));
    }
    Ok(())
}
pub(super) fn validate(row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceRevisionReview {
        return Ok(());
    }
    let receipt: Receipt = serde_json::from_str(raw)?;
    validate_receipt(row, &receipt)
}
pub(super) fn validate_capture(conn: &Connection, row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceRevisionReview {
        return Ok(());
    }
    validate(row, raw)?;
    let stored:(String,String,String,String,String)=conn.query_row("SELECT r.card_id,r.proposal_id,r.receipt_json,p.proposal_json,t.receipt_json FROM workflow_board_cli_source_reviews r JOIN workflow_board_cli_source_revision_proposals p ON p.proposal_id=r.proposal_id JOIN workflow_board_cli_title_reconciliations t ON t.command_id=json_extract(r.receipt_json,'$.input.proposal.proof.receipt.commandId') WHERE r.command_id=?1",[&row.record_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    let receipt: Receipt = serde_json::from_str(raw)?;
    if stored.0 != row.card_id
        || stored.1 != receipt.input.proposal.proposal_id
        || stored.2 != raw
        || stored.3 != serde_json::to_string(&receipt.input.proposal)?
        || stored.4 != serde_json::to_string(&receipt.input.proposal.proof.receipt)?
    {
        return Err(invalid(
            "Source review differs from its immutable native decision/proposal/title ancestry",
        ));
    }
    Ok(())
}
