use super::{Connection, HistoricalRow, Kind, Result, invalid};
use legion_contracts::workflow_board::{
    WorkflowBoardCliOriginalSourceRestorationReceipt as Restoration,
    WorkflowBoardCliSourceReturnReceipt as Receipt,
    WorkflowBoardCliSourceReviewDecision as Decision,
    WorkflowBoardCliTitleSourceReviewReceipt as Review,
};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    receipt: Receipt,
    source_review: Review,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_restoration"
    )]
    original_source_restoration: Option<Restoration>,
}
fn present_restoration<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Restoration>, D::Error> {
    Restoration::deserialize(deserializer).map(Some)
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::hash(&serde_json::to_vec(value)?))
}
fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max
}
fn validate_receipt(
    receipt: &Receipt,
    review: &Review,
    restoration: Option<&Restoration>,
) -> Result<()> {
    let input = &receipt.input;
    let subject = &input.subject;
    let proof = &review.input.proposal.proof;
    let mut unsigned = receipt.clone();
    unsigned.receipt_digest.clear();
    let genesis = review
        .source_revision
        .as_ref()
        .ok_or_else(|| invalid("Source return has no accepted original review"))?;
    let (basis, spec_digest, native_title, capture, min_revision) =
        if let Some(restored) = restoration {
            (
                &restored.source_revision,
                &restored.spec_digest,
                &restored.input.subject.original_title,
                &restored.input.subject.original_capture,
                restored.revision,
            )
        } else {
            (
                genesis,
                &proof.spec_digest,
                &proof.receipt.subject.proposed_title,
                &proof.current_capture,
                proof.card_revision,
            )
        };
    let returned = crate::ownership::parse_iso8601_utc_millis(&receipt.returned_at);
    let reviewed = crate::ownership::parse_iso8601_utc_millis(&review.reviewed_at);
    if serde_json::to_vec(receipt)?.len() > 16 * 1024
        || receipt.receipt_digest != hash(&unsigned)?
        || subject.subject_digest
            != crate::workflow_board_repo::cli_source_return::subject_digest(subject)
                .map_err(|_| invalid("Source return subject cannot be verified"))?
        || subject.schema_version != 1
        || review.input.decision != Decision::Accept
        || !text(&input.command_id, 128)
        || !text(&input.reason, 2048)
        || !text(&receipt.returned_by, 512)
        || !text(&subject.native_title, 512)
        || !text(&subject.expected_source_epoch.epoch_id, 128)
        || receipt.revision
            != subject
                .expected_revision
                .checked_add(1)
                .ok_or_else(|| invalid("Source return revision overflow"))?
        || subject.expected_revision < min_revision
        || receipt.spec_digest != subject.expected_spec_digest
        || receipt.spec_digest != *spec_digest
        || subject.native_title != *native_title
        || subject.project_id != proof.receipt.subject.project_id
        || subject.card_id != proof.receipt.subject.card_id
        || subject.genesis_review_command_id != review.input.command_id
        || subject.source_capture != *capture
        || subject.expected_source_epoch.source_digest != basis.source_digest
        || receipt.source_revision.source_digest != basis.source_digest
        || receipt.source_revision.epoch_id != input.command_id
        || receipt.source_revision.epoch_id == basis.epoch_id
        || receipt.source_revision.epoch_id == subject.expected_source_epoch.epoch_id
        || receipt.source_revision.subject_digest != hash(input)?
        || (subject.expected_source_epoch.epoch_id == basis.epoch_id
            && subject.expected_source_epoch != *basis)
        || !super::digest(&subject.expected_source_epoch.subject_digest)
        || returned.is_none()
        || reviewed.is_none()
    {
        return Err(invalid(
            "Historical source return scope, commitment, epoch or original review differs",
        ));
    }
    Ok(())
}
fn validate_envelope(row: &HistoricalRow, envelope: &Envelope) -> Result<()> {
    let receipt = &envelope.receipt;
    if receipt.input.command_id != row.record_id
        || receipt.input.subject.card_id.as_str() != row.card_id
        || receipt.input.subject.project_id.as_str() != row.source_project_id
    {
        return Err(invalid("Source return archive identity is foreign"));
    }
    let mut original = row.clone();
    original.kind = Kind::SourceRevisionReview;
    original
        .record_id
        .clone_from(&envelope.source_review.input.command_id);
    super::source_review::validate(&original, &serde_json::to_string(&envelope.source_review)?)?;
    if let Some(restored) = &envelope.original_source_restoration {
        super::origin_restoration::validate_receipt(row, restored, &envelope.source_review)?;
    }
    validate_receipt(
        receipt,
        &envelope.source_review,
        envelope.original_source_restoration.as_ref(),
    )
}
pub(super) fn validate(row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceRevisionReturn {
        return Ok(());
    }
    let envelope: Envelope = serde_json::from_str(raw)?;
    validate_envelope(row, &envelope)
}
pub(super) fn validate_capture(conn: &Connection, row: &HistoricalRow, raw: &str) -> Result<()> {
    if row.kind != Kind::SourceRevisionReturn {
        return Ok(());
    }
    let envelope: Envelope = serde_json::from_str(raw)?;
    validate_envelope(row, &envelope)?;
    let (card,receipt,review):(String,String,String)=conn.query_row("SELECT r.card_id,r.receipt_json,g.receipt_json FROM workflow_board_cli_source_returns r JOIN workflow_board_cli_source_reviews g ON g.command_id=json_extract(r.receipt_json,'$.input.subject.genesisReviewCommandId') WHERE r.command_id=?1",[&row.record_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if card != row.card_id
        || receipt != serde_json::to_string(&envelope.receipt)?
        || review != serde_json::to_string(&envelope.source_review)?
    {
        return Err(invalid(
            "Source return archive differs from immutable native custody",
        ));
    }
    if let Some(restored) = &envelope.original_source_restoration {
        let exact:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_source_custody_events e JOIN workflow_board_cli_source_custody_events p ON p.card_id=e.card_id AND p.genesis_review_command_id=e.genesis_review_command_id AND p.kind='restoration' AND p.sequence=(SELECT MAX(sequence) FROM workflow_board_cli_source_custody_events WHERE card_id=e.card_id AND genesis_review_command_id=e.genesis_review_command_id AND kind='restoration' AND sequence<e.sequence) WHERE e.card_id=?1 AND e.kind='return' AND e.epoch_id=?2 AND e.genesis_review_command_id=?3 AND e.receipt_digest=?4 AND p.epoch_id=?5 AND p.receipt_digest=?6)",rusqlite::params![row.card_id,envelope.receipt.input.command_id,envelope.source_review.input.command_id,envelope.receipt.receipt_digest,restored.input.command_id,restored.receipt_digest],|r|r.get(0))?;
        if !exact {
            return Err(invalid(
                "Return restoration ancestry lacks exact immutable custody sequence",
            ));
        }
        let stored = crate::workflow_board_repo::cli_original_source_restoration::get(
            conn,
            &restored.input.command_id,
        )
        .map_err(|_| invalid("Return restoration ancestry is invalid"))?;
        if stored.as_ref() != Some(restored) {
            return Err(invalid(
                "Return restoration ancestry differs from immutable custody",
            ));
        }
    }
    let previous = &envelope.receipt.input.subject.expected_source_epoch;
    let basis_epoch = envelope
        .original_source_restoration
        .as_ref()
        .map_or(envelope.source_review.input.command_id.as_str(), |r| {
            r.input.command_id.as_str()
        });
    if previous.epoch_id != basis_epoch {
        let previous_raw: String = conn.query_row(
            "SELECT receipt_json FROM workflow_board_cli_source_returns WHERE command_id=?1",
            [&previous.epoch_id],
            |r| r.get(0),
        )?;
        let previous_receipt: Receipt = serde_json::from_str(&previous_raw)?;
        validate_receipt(
            &previous_receipt,
            &envelope.source_review,
            envelope.original_source_restoration.as_ref(),
        )?;
        if previous_receipt.source_revision != *previous
            || previous_receipt.revision > envelope.receipt.input.subject.expected_revision
        {
            return Err(invalid(
                "Source return predecessor is foreign or later than its subject",
            ));
        }
    }
    Ok(())
}

pub(super) fn has_restoration(row: &HistoricalRow, raw: &str) -> Result<bool> {
    if row.kind != Kind::SourceRevisionReturn {
        return Ok(false);
    }
    let envelope: Envelope = serde_json::from_str(raw)?;
    Ok(envelope.original_source_restoration.is_some())
}
