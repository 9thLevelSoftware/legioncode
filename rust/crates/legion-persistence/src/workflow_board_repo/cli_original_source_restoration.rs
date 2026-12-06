use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliOriginalSourceRestorationInput as Input,
    WorkflowBoardCliOriginalSourceRestorationHistory as History,
    WorkflowBoardCliOriginalSourceRestorationReceipt as Receipt,
    WorkflowBoardCliOriginalSourceRestorationSubject as Subject,
    WorkflowBoardCliSourceRevisionRef as SourceRef,
    WorkflowBoardCliTitleTransitionCaptureIdentity as Capture,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Serialize;
#[path = "cli_original_source_custody.rs"]
mod custody;
pub use custody::ReviewedSourceBasis;
pub(super) use custody::{basis, record_return};
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_original_source_restoration",
        source,
    }
}
fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| blocked("Cannot encode original source custody"))
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        json(value)?.as_bytes(),
    ))
}
fn digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}
pub fn subject_digest(subject: &Subject) -> Result<String> {
    let mut unsigned = subject.clone();
    unsigned.subject_digest.clear();
    hash(&unsigned)
}
fn validate_subject(subject: &Subject) -> Result<()> {
    if subject.schema_version != 1
        || subject.expected_revision == 0
        || subject.subject_digest != subject_digest(subject)?
        || json(subject)?.len() > 16 * 1024
        || [&subject.original_title, &subject.current_native_title]
            .iter()
            .any(|s| s.trim().is_empty() || s.trim() != s.as_str() || s.len() > 512)
        || subject.original_title == subject.current_native_title
        || ![
            &subject.expected_spec_digest,
            &subject.original_native_spec_digest,
            &subject.expected_source_epoch.source_digest,
            &subject.expected_source_epoch.subject_digest,
            &subject.original_capture.source_digest,
            &subject.original_capture.manifest_digest,
            &subject.original_source_spec.digest,
        ]
        .iter()
        .all(|s| digest(s))
        || subject.original_capture.capture_version != 1
        || subject.original_capture.omitted_file_count != 0
        || !(1..=4096).contains(&subject.original_capture.file_count)
        || !legion_contracts::workflow_board::is_valid_input_path(
            &subject.original_source_spec.path,
        )
    {
        return Err(blocked(
            "Original restoration requires an exact complete versioned subject",
        ));
    }
    Ok(())
}
pub fn require_subject(conn: &Connection, subject: &Subject) -> Result<()> {
    validate_subject(subject)?;
    let card = super::get_card_detail(conn, subject.card_id.as_str())?.card;
    let review = super::cli_source_revision::genesis_review(conn, &card.card_id)?;
    let proof = &review.input.proposal.proof;
    let current = super::cli_source_revision::current_basis(conn, &card.card_id)?
        .ok_or_else(|| blocked("Reviewed source basis missing"))?;
    let draft = super::cli_adoption_spec_mapping::adoption(conn, &card.card_id)?
        .ok_or_else(|| blocked("CLI origin missing"))?;
    let selected = super::cli_adoption_spec_mapping::manifest(&draft)?
        .selected_spec
        .as_ref()
        .ok_or_else(|| blocked("Original selected Spec missing"))?;
    if card.project_id != subject.project_id.as_str()
        || card.archived_at.is_some()
        || card.status != "active"
        || !matches!(card.stage.as_str(), "spec" | "plan" | "execute" | "ship")
        || u64::try_from(card.revision).ok() != Some(subject.expected_revision)
        || card.spec_digest.as_deref() != Some(subject.expected_spec_digest.as_str())
        || current.restored_original
        || current.reference != subject.expected_source_epoch
        || current.native_spec_digest != subject.expected_spec_digest
        || current.native_title != card.title
        || card.title != subject.current_native_title
        || proof.receipt.subject.proposed_title != card.title
        || review.input.command_id != subject.genesis_review_command_id
        || proof.original_capture != subject.original_capture
        || selected != &subject.original_source_spec
        || selected.digest != proof.original_spec_digest
        || draft.source_digest != subject.original_capture.source_digest
        || proof.receipt.subject.expected_spec_digest != subject.original_native_spec_digest
        || proof.receipt.subject.original_title != subject.original_title
    {
        return Err(blocked(
            "Original source restoration subject is stale or unsupported",
        ));
    }
    super::cli_source_revision::require_supported(conn, &card.card_id)?;
    super::cli_adoption_spec_mapping::validate_current_subject(conn, &card.card_id)
}
fn read(conn: &Connection, command: &str) -> Result<Option<Receipt>> {
    let raw:Option<(String,String)>=conn.query_row("SELECT card_id,receipt_json FROM workflow_board_cli_origin_restorations WHERE command_id=?1",[command],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    raw.map(|(card, raw)| {
        if raw.len() > 24 * 1024 {
            return Err(blocked("Original restoration receipt exceeds bounds"));
        }
        let row: Receipt =
            serde_json::from_str(&raw).map_err(|_| blocked("Original restoration is malformed"))?;
        if row.input.command_id != command || row.input.subject.card_id.as_str() != card {
            return Err(blocked("Original restoration row is foreign"));
        }
        validate_receipt(&row)?;
        Ok(row)
    })
    .transpose()
}
pub fn get(conn: &Connection, command: &str) -> Result<Option<Receipt>> {
    read(conn, command)
}
fn validate_receipt(row: &Receipt) -> Result<()> {
    validate_subject(&row.input.subject)?;
    let mut unsigned = row.clone();
    unsigned.receipt_digest.clear();
    if row.receipt_digest != hash(&unsigned)?
        || row.revision
            != row
                .input
                .subject
                .expected_revision
                .checked_add(1)
                .ok_or_else(|| blocked("Revision overflow"))?
        || !digest(&row.spec_digest)
        || row.spec_digest == row.input.subject.expected_spec_digest
        || row.source_revision.epoch_id != row.input.command_id
        || row.source_revision.epoch_id == row.input.subject.expected_source_epoch.epoch_id
        || row.source_revision.source_digest != row.input.subject.original_capture.source_digest
        || row.source_revision.subject_digest != hash(&row.input)?
        || row.restored_by.trim().is_empty()
        || row.restored_by.len() > 512
        || row.input.reason.trim().is_empty()
        || row.input.reason.len() > 2048
        || crate::ownership::parse_iso8601_utc_millis(&row.restored_at).is_none()
    {
        return Err(blocked("Original restoration commitment or scope differs"));
    }
    if row.input.command_id.is_empty() || row.input.command_id.len() > 128 {
        return Err(blocked("Invalid historical restoration identity"));
    }
    Ok(())
}
pub fn validate_historical_receipt(
    row: &Receipt,
    review: &legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewReceipt,
) -> Result<()> {
    validate_receipt(row)?;
    let subject = &row.input.subject;
    let proof = &review.input.proposal.proof;
    if review.input.decision
        != legion_contracts::workflow_board::WorkflowBoardCliSourceReviewDecision::Accept
        || review.input.command_id != subject.genesis_review_command_id
        || proof.receipt.subject.project_id != subject.project_id
        || proof.receipt.subject.card_id != subject.card_id
        || proof.original_capture != subject.original_capture
        || proof.original_spec_digest != subject.original_source_spec.digest
        || proof.receipt.subject.source_spec_path != subject.original_source_spec.path
        || proof.receipt.subject.expected_spec_digest != subject.original_native_spec_digest
        || proof.receipt.subject.proposed_title != subject.current_native_title
        || proof.receipt.subject.original_title != subject.original_title
        || proof.spec_digest != subject.expected_spec_digest
        || proof.current_capture.source_digest != subject.expected_source_epoch.source_digest
        || (subject.expected_source_epoch.epoch_id == review.input.command_id
            && review.source_revision.as_ref() != Some(&subject.expected_source_epoch))
    {
        return Err(blocked(
            "Historical original restoration differs from accepted source review",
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
            "SELECT actor_session FROM workflow_board_cli_origin_restorations WHERE command_id=?1",
            [&input.command_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let card = super::get_card_detail(conn, input.subject.card_id.as_str())?.card;
    if row.input != *input
        || row.restored_by != actor.subject
        || session != actor.session
        || card.project_id != input.subject.project_id.as_str()
        || card.status != "active"
        || card.archived_at.is_some()
        || u64::try_from(card.revision).ok() != Some(row.revision)
        || card.spec_digest.as_deref() != Some(row.spec_digest.as_str())
        || super::cli_source_revision::current_ref(conn, &card.card_id)?.as_ref()
            != Some(&row.source_revision)
    {
        return Err(blocked(
            "Original restoration replay cannot restore older custody",
        ));
    }
    Ok(Some(row))
}
pub fn commit(
    conn: &Connection,
    input: &Input,
    new_spec_digest: &str,
    actor: DecisionPrincipal<'_>,
    now: &str,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    super::cli_source_reconciliation::require_authority(conn, actor, now)?;
    require_subject(conn, &input.subject)?;
    if input.command_id.trim() != input.command_id
        || input.command_id.is_empty()
        || input.command_id.len() > 128
        || input.reason.trim().is_empty()
        || input.reason.len() > 2048
        || !digest(new_spec_digest)
        || new_spec_digest == input.subject.expected_spec_digest
    {
        return Err(blocked(
            "Original restoration requires exact command, reason and new Spec digest",
        ));
    }
    let duplicate:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_source_reviews WHERE command_id=?1 UNION ALL SELECT 1 FROM workflow_board_cli_source_returns WHERE command_id=?1)",[&input.command_id],|r|r.get(0)).map_err(sql)?;
    if duplicate {
        return Err(blocked(
            "Original restoration epoch identity is already used",
        ));
    }
    verify()?;
    let old = super::get_card_detail(conn, input.subject.card_id.as_str())?.card;
    let updated = super::spec_approvals::update_spec_for_source_custody(
        conn,
        &super::types::UpdateSpecInput {
            card_id: input.subject.card_id.as_str(),
            revision_id: &format!("source-restoration:{}", input.command_id),
            expected_revision: i64::try_from(input.subject.expected_revision)
                .map_err(|_| blocked("Revision overflow"))?,
            title: Some(&input.subject.original_title),
            brief: None,
            intake_goal: None,
            input_paths_json: None,
            spec_json: None,
            spec_digest: Some(new_spec_digest),
            wireframes_digest: None,
            clear_wireframes_digest: false,
        },
        now,
    )?
    .card;
    if updated.brief != old.brief
        || updated.spec_json != old.spec_json
        || updated.intake_goal != old.intake_goal
        || updated.input_paths_json != old.input_paths_json
        || updated.wireframes_digest != old.wireframes_digest
        || updated.source_type != old.source_type
        || updated.assistance_mode != old.assistance_mode
        || updated.title != input.subject.original_title
        || updated.stage != "spec"
        || updated.status != "active"
    {
        return Err(blocked(
            "Original restoration must preserve unrelated native Spec fields",
        ));
    }
    let mut row = Receipt {
        input: input.clone(),
        revision: u64::try_from(updated.revision).map_err(|_| blocked("Revision overflow"))?,
        spec_digest: new_spec_digest.into(),
        source_revision: SourceRef {
            epoch_id: input.command_id.clone(),
            subject_digest: hash(input)?,
            source_digest: input.subject.original_capture.source_digest.clone(),
        },
        restored_by: actor.subject.into(),
        restored_at: now.into(),
        receipt_digest: String::new(),
    };
    row.receipt_digest = hash(&row)?;
    conn.execute("INSERT INTO workflow_board_cli_origin_restorations(command_id,card_id,actor_session,receipt_json) VALUES(?1,?2,?3,?4)",params![input.command_id,input.subject.card_id.as_str(),actor.session,json(&row)?]).map_err(sql)?;
    custody::append(
        conn,
        input.subject.card_id.as_str(),
        &input.subject.genesis_review_command_id,
        "restoration",
        &row.source_revision,
        &row.receipt_digest,
    )?;
    verify()?;
    super::cli_source_reconciliation::require_authority(conn, actor, now)?;
    tx.commit()?;
    Ok(row)
}
pub fn history(conn: &Connection, card: &str) -> Result<History> {
    let mut stmt=conn.prepare("SELECT command_id FROM workflow_board_cli_origin_restorations WHERE card_id=?1 ORDER BY rowid DESC LIMIT 21").map_err(sql)?;
    let ids = stmt
        .query_map([card], |r| r.get::<_, String>(0))
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let truncated = ids.len() > 20;
    let receipts = ids
        .into_iter()
        .take(20)
        .map(|id| read(conn, &id)?.ok_or_else(|| blocked("Restoration history missing")))
        .collect::<Result<Vec<_>>>()?;
    Ok(History {
        receipts,
        truncated,
    })
}
