use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::workflow_board::WorkflowBoardCliSourceReturnReceipt as Receipt;
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReturnSubject as Subject, WorkflowBoardCliSourceRevisionRef as SourceRef,
    WorkflowBoardReturnCliSourceForRevisionInput as Input,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Serialize;
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_source_return",
        source,
    }
}
fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| blocked("Cannot encode source return"))
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        json(value)?.as_bytes(),
    ))
}
pub fn subject_digest(subject: &Subject) -> Result<String> {
    let mut unsigned = subject.clone();
    unsigned.subject_digest.clear();
    hash(&unsigned)
}
pub(super) fn read(conn: &Connection, command: &str) -> Result<Option<Receipt>> {
    let raw:Option<(String,String)>=conn.query_row("SELECT card_id,receipt_json FROM workflow_board_cli_source_returns WHERE command_id=?1",[command],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    raw.map(|(card, raw)| {
        if raw.len() > 16 * 1024 {
            return Err(blocked("Source return receipt exceeds bounds"));
        }
        let receipt: Receipt =
            serde_json::from_str(&raw).map_err(|_| blocked("Source return is malformed"))?;
        let mut unsigned = receipt.clone();
        unsigned.receipt_digest.clear();
        let subject = &receipt.input.subject;
        if receipt.receipt_digest != hash(&unsigned)?
            || subject.subject_digest != subject_digest(subject)?
            || subject.schema_version != 1
            || receipt.returned_by.trim().is_empty()
            || receipt.returned_by.len() > 512
            || crate::ownership::parse_iso8601_utc_millis(&receipt.returned_at).is_none()
            || receipt.input.reason.trim().is_empty()
            || receipt.input.reason.len() > 2048
            || subject.expected_source_epoch.source_digest != subject.source_capture.source_digest
            || receipt.input.command_id != command
            || subject.card_id.as_str() != card
            || receipt.revision
                != subject
                    .expected_revision
                    .checked_add(1)
                    .ok_or_else(|| blocked("Source return revision overflow"))?
            || receipt.spec_digest != subject.expected_spec_digest
            || receipt.source_revision.epoch_id != command
            || receipt.source_revision.epoch_id == subject.expected_source_epoch.epoch_id
            || receipt.source_revision.subject_digest != hash(&receipt.input)?
            || receipt.source_revision.source_digest != subject.source_capture.source_digest
        {
            return Err(blocked("Source return commitment or epoch is malformed"));
        }
        Ok(receipt)
    })
    .transpose()
}
pub(super) fn current_for_genesis(
    conn: &Connection,
    card: &str,
    genesis: &SourceRef,
) -> Result<Option<SourceRef>> {
    let command: Option<String> = conn
        .query_row(
            "SELECT return_command_id FROM workflow_board_cli_source_epochs WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let latest:Option<String>=conn.query_row("SELECT command_id FROM workflow_board_cli_source_returns WHERE card_id=?1 AND json_extract(receipt_json,'$.input.subject.genesisReviewCommandId')=?2 AND NOT EXISTS(SELECT 1 FROM workflow_board_cli_source_custody_events e WHERE e.card_id=workflow_board_cli_source_returns.card_id AND e.kind='return' AND e.epoch_id=workflow_board_cli_source_returns.command_id) ORDER BY rowid DESC LIMIT 1",params![card,genesis.epoch_id],|r|r.get(0)).optional().map_err(sql)?;
    if command != latest {
        return Err(blocked(
            "Source return head is missing or older than immutable custody",
        ));
    }
    let Some(command) = command else {
        return Ok(None);
    };
    let row = read(conn, &command)?.ok_or_else(|| blocked("Current source return is missing"))?;
    let review = super::cli_source_revision::genesis_review(conn, card)?;
    if row.input.subject.card_id.as_str() != card
        || row.input.subject.genesis_review_command_id != genesis.epoch_id
        || row.source_revision.epoch_id == genesis.epoch_id
        || row.input.subject.project_id != review.input.proposal.proof.receipt.subject.project_id
        || row.source_revision.source_digest != genesis.source_digest
        || row.input.subject.source_capture != review.input.proposal.proof.current_capture
        || row.spec_digest != review.input.proposal.proof.spec_digest
    {
        return Err(blocked(
            "Source return is foreign to its immutable source review",
        ));
    }
    Ok(Some(row.source_revision))
}
pub fn require_subject(conn: &Connection, subject: &Subject) -> Result<()> {
    let card = super::get_card_detail(conn, subject.card_id.as_str())?.card;
    let genesis = super::cli_source_revision::genesis_review(conn, &card.card_id)?;
    let basis = super::cli_source_revision::current_basis(conn, &card.card_id)?
        .ok_or_else(|| blocked("Reviewed source basis missing"))?;
    if subject.schema_version != 1
        || subject.subject_digest != subject_digest(subject)?
        || card.project_id != subject.project_id.as_str()
        || card.archived_at.is_some()
        || card.status == "completed"
        || !matches!(card.stage.as_str(), "plan" | "execute" | "ship")
        || u64::try_from(card.revision).ok() != Some(subject.expected_revision)
        || card.spec_digest.as_deref() != Some(subject.expected_spec_digest.as_str())
        || card.title != subject.native_title
        || super::cli_source_revision::current_ref(conn, &card.card_id)?.as_ref()
            != Some(&subject.expected_source_epoch)
        || genesis.input.command_id != subject.genesis_review_command_id
        || basis.source_capture != subject.source_capture
        || basis.native_spec_digest != subject.expected_spec_digest
        || basis.native_title != subject.native_title
    {
        return Err(blocked(
            "Reviewed source return subject is stale or unsupported",
        ));
    }
    Ok(())
}
pub fn replay(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
) -> Result<Option<Receipt>> {
    let Some(row) = read(conn, &input.command_id)? else {
        return Ok(None);
    };
    let session: String = conn
        .query_row(
            "SELECT actor_session FROM workflow_board_cli_source_returns WHERE command_id=?1",
            [&input.command_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let card = super::get_card_detail(conn, input.subject.card_id.as_str())?.card;
    if row.input != *input
        || row.returned_by != actor.subject
        || session != actor.session
        || u64::try_from(card.revision).ok() != Some(row.revision)
        || card.spec_digest.as_deref() != Some(row.spec_digest.as_str())
        || super::cli_source_revision::current_ref(conn, &card.card_id)?.as_ref()
            != Some(&row.source_revision)
    {
        return Err(blocked("Source return replay cannot restore older custody"));
    }
    Ok(Some(row))
}
pub fn commit(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    super::cli_source_reconciliation::require_authority(conn, actor, now)?;
    require_subject(conn, &input.subject)?;
    if input.command_id.trim().is_empty()
        || input.command_id.len() > 128
        || input.reason.trim().is_empty()
        || input.reason.len() > 2048
    {
        return Err(blocked("Source return requires bounded command and reason"));
    }
    require_new_epoch_identity(conn, &input.command_id)?;
    verify()?;
    let mut receipt = Receipt {
        input: input.clone(),
        revision: input
            .subject
            .expected_revision
            .checked_add(1)
            .ok_or_else(|| blocked("Revision overflow"))?,
        spec_digest: input.subject.expected_spec_digest.clone(),
        source_revision: SourceRef {
            epoch_id: input.command_id.clone(),
            subject_digest: hash(input)?,
            source_digest: input.subject.source_capture.source_digest.clone(),
        },
        returned_by: actor.subject.into(),
        returned_at: now.into(),
        receipt_digest: String::new(),
    };
    if receipt.source_revision.epoch_id == input.subject.expected_source_epoch.epoch_id {
        return Err(blocked("Source return requires a new epoch identity"));
    }
    receipt.receipt_digest = hash(&receipt)?;
    conn.execute("INSERT INTO workflow_board_cli_source_returns(command_id,card_id,actor_session,receipt_json) VALUES(?1,?2,?3,?4)",params![input.command_id,input.subject.card_id.as_str(),actor.session,json(&receipt)?]).map_err(sql)?;
    super::plan_return::return_reviewed_source_for_revision(
        conn,
        &super::types_m2::ReturnForRevisionInput {
            card_id: input.subject.card_id.as_str(),
            revision_id: &format!("source-return:{}", input.command_id),
            expected_revision: i64::try_from(input.subject.expected_revision)
                .map_err(|_| blocked("Revision overflow"))?,
            target_stage: "spec",
            reason: &input.reason,
        },
        now,
    )?;
    if !super::cli_original_source_restoration::record_return(conn, &receipt)? {
        let changed=conn.execute("UPDATE workflow_board_cli_source_epochs SET return_command_id=?2 WHERE card_id=?1 AND review_command_id=?3",params![input.subject.card_id.as_str(),input.command_id,input.subject.genesis_review_command_id]).map_err(sql)?;
        if changed != 1 {
            return Err(blocked("Source return epoch head changed"));
        }
    }
    verify()?;
    tx.commit()?;
    Ok(receipt)
}

pub fn history(
    conn: &Connection,
    card: &str,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliSourceReturnHistory> {
    let mut stmt=conn.prepare("SELECT command_id FROM workflow_board_cli_source_returns WHERE card_id=?1 ORDER BY rowid DESC LIMIT 21").map_err(sql)?;
    let ids = stmt
        .query_map([card], |r| r.get::<_, String>(0))
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let truncated = ids.len() > 20;
    let receipts = ids
        .into_iter()
        .take(20)
        .map(|id| {
            let receipt =
                read(conn, &id)?.ok_or_else(|| blocked("Source return history missing"))?;
            if receipt.input.subject.card_id.as_str() != card {
                return Err(blocked("Source return history is foreign"));
            }
            Ok(receipt)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(
        legion_contracts::workflow_board::WorkflowBoardCliSourceReturnHistory {
            receipts,
            truncated,
        },
    )
}

pub fn require_explicit_route(conn: &Connection, card: &str, target: &str) -> Result<()> {
    if target == "spec" && super::cli_source_revision::current_ref(conn, card)?.is_some() {
        return Err(blocked(
            "Reviewed CLI source must use the exact source return action to reopen Spec with new custody.",
        ));
    }
    Ok(())
}

pub fn require_new_epoch_identity(conn: &Connection, command: &str) -> Result<()> {
    let exists:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_source_reviews WHERE command_id=?1 UNION ALL SELECT 1 FROM workflow_board_cli_source_returns WHERE command_id=?1)",[command],|r|r.get(0)).map_err(sql)?;
    if exists {
        return Err(blocked(
            "Source epoch command identity was already used by immutable review or return custody",
        ));
    }
    Ok(())
}
