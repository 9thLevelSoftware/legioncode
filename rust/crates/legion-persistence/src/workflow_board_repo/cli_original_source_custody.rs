use super::{Capture, Connection, Result, SourceRef, blocked, params, read, sql};
#[derive(Debug, Clone)]
pub struct ReviewedSourceBasis {
    pub reference: SourceRef,
    pub source_capture: Capture,
    pub native_title: String,
    pub native_spec_digest: String,
    pub restored_original: bool,
}
pub(super) fn append(
    conn: &Connection,
    card: &str,
    genesis: &str,
    kind: &str,
    reference: &SourceRef,
    receipt_digest: &str,
) -> Result<()> {
    let count:u64=conn.query_row("SELECT count(*) FROM workflow_board_cli_source_custody_events WHERE card_id=?1 AND genesis_review_command_id=?2",params![card,genesis],|r|r.get(0)).map_err(sql)?;
    if count >= 256 {
        return Err(blocked(
            "Source custody history exceeds bounded current epoch chain",
        ));
    }
    conn.execute("INSERT INTO workflow_board_cli_source_custody_events(card_id,sequence,genesis_review_command_id,kind,epoch_id,receipt_digest) SELECT ?1,coalesce(max(sequence),0)+1,?2,?3,?4,?5 FROM workflow_board_cli_source_custody_events WHERE card_id=?1",params![card,genesis,kind,reference.epoch_id,receipt_digest]).map_err(sql)?;
    Ok(())
}
pub(crate) fn record_return(
    conn: &Connection,
    row: &legion_contracts::workflow_board::WorkflowBoardCliSourceReturnReceipt,
) -> Result<bool> {
    let card = row.input.subject.card_id.as_str();
    let genesis = &row.input.subject.genesis_review_command_id;
    let active:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_source_custody_events WHERE card_id=?1 AND genesis_review_command_id=?2)",params![card,genesis],|r|r.get(0)).map_err(sql)?;
    if active {
        append(
            conn,
            card,
            genesis,
            "return",
            &row.source_revision,
            &row.receipt_digest,
        )?;
    }
    Ok(active)
}
pub(crate) fn basis(
    conn: &Connection,
    card: &str,
    genesis: &SourceRef,
) -> Result<ReviewedSourceBasis> {
    let review = crate::workflow_board_repo::cli_source_revision::genesis_review(conn, card)?;
    let proof = &review.input.proposal.proof;
    let reference =
        crate::workflow_board_repo::cli_source_return::current_for_genesis(conn, card, genesis)?
            .unwrap_or_else(|| genesis.clone());
    let mut basis = ReviewedSourceBasis {
        reference,
        source_capture: proof.current_capture.clone(),
        native_title: proof.receipt.subject.proposed_title.clone(),
        native_spec_digest: proof.spec_digest.clone(),
        restored_original: false,
    };
    let mut stmt=conn.prepare("SELECT kind,epoch_id,receipt_digest FROM workflow_board_cli_source_custody_events WHERE card_id=?1 AND genesis_review_command_id=?2 ORDER BY sequence LIMIT 257").map_err(sql)?;
    let rows = stmt
        .query_map(params![card, genesis.epoch_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if rows.len() > 256 {
        return Err(blocked("Source custody history exceeds verification bound"));
    }
    for (kind, id, digest) in rows {
        if kind == "restoration" {
            let row =
                read(conn, &id)?.ok_or_else(|| blocked("Original restoration custody missing"))?;
            let subject = &row.input.subject;
            if basis.restored_original
                || row.receipt_digest != digest
                || subject.genesis_review_command_id != genesis.epoch_id
                || subject.card_id.as_str() != card
                || subject.project_id != proof.receipt.subject.project_id
                || subject.expected_source_epoch != basis.reference
                || subject.expected_spec_digest != basis.native_spec_digest
                || subject.current_native_title != basis.native_title
                || subject.original_capture != proof.original_capture
                || subject.original_native_spec_digest != proof.receipt.subject.expected_spec_digest
                || subject.original_source_spec.path != proof.receipt.subject.source_spec_path
                || subject.original_source_spec.digest != proof.original_spec_digest
                || subject.original_title != proof.receipt.subject.original_title
            {
                return Err(blocked("Original restoration custody ancestry differs"));
            }
            basis = ReviewedSourceBasis {
                reference: row.source_revision,
                source_capture: subject.original_capture.clone(),
                native_title: subject.original_title.clone(),
                native_spec_digest: row.spec_digest,
                restored_original: true,
            };
        } else if kind == "return" && basis.restored_original {
            let row = crate::workflow_board_repo::cli_source_return::read(conn, &id)?
                .ok_or_else(|| blocked("Restored source return custody missing"))?;
            let subject = &row.input.subject;
            if row.receipt_digest != digest
                || subject.card_id.as_str() != card
                || subject.project_id != proof.receipt.subject.project_id
                || subject.genesis_review_command_id != genesis.epoch_id
                || subject.expected_source_epoch != basis.reference
                || subject.expected_spec_digest != basis.native_spec_digest
                || subject.native_title != basis.native_title
                || subject.source_capture != basis.source_capture
            {
                return Err(blocked("Restored source return custody ancestry differs"));
            }
            basis.reference = row.source_revision;
        } else {
            return Err(blocked("Unknown or misplaced source custody event"));
        }
    }
    Ok(basis)
}
