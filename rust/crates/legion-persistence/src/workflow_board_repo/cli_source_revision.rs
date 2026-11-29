use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReviewDecision as Decision,
    WorkflowBoardCliSourceRevisionRef as SourceRef,
    WorkflowBoardCliTitleSourceReviewReceipt as Receipt,
    WorkflowBoardCliTitleSourceRevisionProposal as Proposal,
    WorkflowBoardCliTitleTransitionProofStatus as Status,
    WorkflowBoardReviewCliTitleSourceRevisionInput as Review,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Serialize;
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_source_revision",
        source,
    }
}
fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| blocked("Cannot encode source review"))
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        json(value)?.as_bytes(),
    ))
}
pub fn proposal_digest(proposal: &Proposal) -> Result<String> {
    let mut unsigned = proposal.clone();
    unsigned.proposal_digest.clear();
    hash(&unsigned)
}
fn validate(proposal: &Proposal) -> Result<()> {
    let proof = &proposal.proof;
    let mut unsigned = proof.clone();
    unsigned.proof_digest.clear();
    if json(proposal)?.len() > 32 * 1024
        || proposal.schema_version != "selectedSpecTitle/v1"
        || proposal.proposal_id.is_empty()
        || proposal.proposal_id.len() > 128
        || proposal.proposal_digest != proposal_digest(proposal)?
        || proof.proof_digest != hash(&unsigned)?
        || proof.status != Status::Proven
        || !proof.blockers.is_empty()
        || proof.original_capture.omitted_file_count != 0
        || proof.current_capture.omitted_file_count != 0
        || proof.reconstructed_source_digest.as_deref()
            != Some(proof.original_capture.source_digest.as_str())
        || proof.reconstructed_spec_digest.as_deref() != Some(proof.original_spec_digest.as_str())
    {
        return Err(blocked(
            "Source revision requires an exact complete proven title transition",
        ));
    }
    Ok(())
}
pub fn require_subject(conn: &Connection, proposal: &Proposal) -> Result<()> {
    validate(proposal)?;
    let proof = &proposal.proof;
    let title = &proof.receipt.subject;
    let card = super::get_card_detail(conn, title.card_id.as_str())?.card;
    if card.project_id != title.project_id.as_str()
        || card.archived_at.is_some()
        || card.status == "completed"
        || u64::try_from(card.revision).ok() != Some(proof.card_revision)
        || card.spec_digest.as_deref() != Some(proof.spec_digest.as_str())
        || card.title != title.proposed_title
        || card.stage != "spec"
        || current_ref(conn, &card.card_id)?.map(|r| r.epoch_id) != proposal.expected_source_epoch
    {
        return Err(blocked("Source revision native subject or epoch changed"));
    }
    let history = super::cli_source_reconciliation::history(conn, &card.card_id)?;
    if !history.receipts.contains(&proof.receipt) {
        return Err(blocked("Original title acceptance is unavailable"));
    }
    let import = super::get_cli_import_by_card(conn, &card.card_id)?
        .ok_or_else(|| blocked("CLI origin missing"))?;
    if import.source_digest != proof.original_capture.source_digest
        || import.source_digest != title.imported_source_digest
    {
        return Err(blocked("Source revision does not bind immutable origin"));
    }
    require_supported(conn, &card.card_id)
}
pub fn require_supported(conn: &Connection, card: &str) -> Result<()> {
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("CLI adoption missing"))?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    if draft.assurance_source.as_ref().is_some_and(|a| {
        !a.records.is_empty() || a.unavailable_count != 0 || a.omitted_source_count != 0
    }) || draft.historical_method_choices.as_ref().is_some_and(|h| {
        h.state != legion_contracts::workflow_board::WorkflowBoardCliMethodHistoryState::Absent
    }) || manifest.obligations.iter().any(|r| {
        r.key.starts_with("preparation/comparisons")
            || r.key.starts_with("selectedSpec/decisions")
                && r.payload
                    .as_ref()
                    .is_none_or(|p| p.as_array().is_none_or(|a| !a.is_empty()))
    }) {
        return Err(blocked(
            "Source title successor does not support auxiliary source authority",
        ));
    }
    let plan = draft
        .plan_obligations
        .as_ref()
        .ok_or_else(|| blocked("Plan source obligations missing"))?;
    for row in &plan.obligations {
        if row.key.contains("verificationOutput") || row.key.starts_with("integrationSource/") {
            return Err(blocked(
                "Source-bound execution sidecars require separate review",
            ));
        }
        if row.kind==legion_contracts::workflow_board::WorkflowBoardCliPlanSourceObligationKind::AcceptanceMethod {
            let payload=row.payload.as_ref().ok_or_else(||blocked("Source method unavailable"))?;
            if row.key.starts_with("acceptanceMappings/") && (payload["methodSelection"].as_str().is_some_and(|s|s!="sole_method")
                || payload["methods"].as_array().is_none_or(|methods|methods.len()!=1 || methods[0]["kind"]!="task_check")) {
                return Err(blocked("Only unchanged sole task-check source methods support title successor"));
            }
        }
    }
    Ok(())
}
pub fn propose(
    conn: &Connection,
    proposal: &Proposal,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    super::cli_source_reconciliation::require_authority(conn, actor, now)?;
    require_subject(conn, proposal)?;
    conn.execute("INSERT INTO workflow_board_cli_source_revision_proposals(proposal_id,card_id,actor_session,proposal_json) VALUES(?1,?2,?3,?4)",params![proposal.proposal_id,proposal.proof.receipt.subject.card_id.as_str(),actor.session,json(proposal)?]).map_err(sql)?;
    tx.commit()
}
fn receipt(conn: &Connection, command: &str) -> Result<Option<Receipt>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT receipt_json FROM workflow_board_cli_source_reviews WHERE command_id=?1",
            [command],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    raw.map(|raw| serde_json::from_str(&raw).map_err(|_| blocked("Source review is malformed")))
        .transpose()
}
fn genesis_ref(conn: &Connection, card: &str) -> Result<Option<SourceRef>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT review_command_id FROM workflow_board_cli_source_epochs WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    let Some(id) = id else {
        let accepted:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_source_reviews WHERE card_id=?1 AND json_extract(receipt_json,'$.input.decision')='accept')",[card],|r|r.get(0)).map_err(sql)?;
        if accepted {
            return Err(blocked("Accepted source review has no current epoch"));
        }
        return Ok(None);
    };
    let row = receipt(conn, &id)?.ok_or_else(|| blocked("Current source review missing"))?;
    let mut unsigned = row.clone();
    unsigned.receipt_digest.clear();
    validate(&row.input.proposal)?;
    if row.receipt_digest != hash(&unsigned)?
        || row.input.command_id != id
        || row.input.decision != Decision::Accept
        || row.input.proposal.proof.receipt.subject.card_id.as_str() != card
    {
        return Err(blocked("Current source review is malformed or foreign"));
    }
    let reference = row
        .source_revision
        .ok_or_else(|| blocked("Current source epoch missing"))?;
    if reference.epoch_id != id
        || reference.subject_digest != hash(&row.input)?
        || reference.source_digest != row.input.proposal.proof.current_capture.source_digest
    {
        return Err(blocked("Source epoch commitment is malformed"));
    }
    Ok(Some(reference))
}
pub fn current_basis(
    conn: &Connection,
    card: &str,
) -> Result<Option<super::cli_original_source_restoration::ReviewedSourceBasis>> {
    let Some(genesis) = genesis_ref(conn, card)? else {
        return Ok(None);
    };
    super::cli_original_source_restoration::basis(conn, card, &genesis).map(Some)
}
pub fn current_ref(conn: &Connection, card: &str) -> Result<Option<SourceRef>> {
    Ok(current_basis(conn, card)?.map(|basis| basis.reference))
}
pub fn genesis_review(conn: &Connection, card: &str) -> Result<Receipt> {
    let reference =
        genesis_ref(conn, card)?.ok_or_else(|| blocked("Accepted source review missing"))?;
    receipt(conn, &reference.epoch_id)?.ok_or_else(|| blocked("Accepted source review missing"))
}
pub fn original_title_for_current(
    conn: &Connection,
    card: &super::types::CardRow,
) -> Result<Option<String>> {
    let Some(basis) = current_basis(conn, &card.card_id)? else {
        return Ok(None);
    };
    let row = genesis_review(conn, &card.card_id)?;
    let title = &row.input.proposal.proof.receipt.subject;
    if card.title != basis.native_title {
        return Err(blocked("Reviewed source title is stale"));
    }
    Ok(Some(title.original_title.clone()))
}
pub fn effective_source_digest(conn: &Connection, card: &str, origin: &str) -> Result<String> {
    let Some(reference) = current_ref(conn, card)? else {
        return Ok(origin.into());
    };
    let basis =
        current_basis(conn, card)?.ok_or_else(|| blocked("Reviewed source basis missing"))?;
    if basis.restored_original {
        let current = super::get_card_detail(conn, card)?.card;
        if current.title != basis.native_title
            || current.spec_digest.as_deref() != Some(basis.native_spec_digest.as_str())
            || basis.source_capture.source_digest != origin
        {
            return Err(blocked(
                "Restored original source requires its exact native Spec subject",
            ));
        }
        return Ok(basis.reference.source_digest);
    }
    let row = genesis_review(conn, card)?;
    let mapping = super::cli_adoption_receipts::get(
        conn,
        row.mapping_receipt_id
            .as_deref()
            .ok_or_else(|| blocked("Reviewed source mapping missing"))?,
    )?
    .ok_or_else(|| blocked("Reviewed source mapping missing"))?;
    let current = super::get_card_detail(conn, card)?.card;
    let confirmed:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_spec_mapping_confirmations WHERE receipt_id=?1 AND receipt_digest=?2)",params![mapping.input.receipt_id,mapping.digest],|r|r.get(0)).map_err(sql)?;
    if !confirmed
        || mapping.input.card_id != card
        || mapping.input.phase != super::cli_adoption_receipts::Phase::Spec
        || mapping.input.source_digest != origin
        || mapping.input.subject_digest != row.input.proposal.proof.spec_digest
        || current.spec_digest.as_deref() != Some(mapping.input.subject_digest.as_str())
        || current.title != row.input.proposal.proof.receipt.subject.proposed_title
        || mapping.input.mapping_evidence["sourceRevision"]
            != serde_json::to_value(&row.source_revision)
                .map_err(|_| blocked("Cannot encode source epoch"))?
    {
        return Err(blocked(
            "Reviewed source requires its exact confirmed Spec mapping subject",
        ));
    }
    Ok(reference.source_digest)
}
pub fn review(
    conn: &Connection,
    input: &Review,
    actor: DecisionPrincipal<'_>,
    now: &str,
    mut verify_source: impl FnMut() -> Result<()>,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    super::cli_source_reconciliation::require_authority(conn, actor, now)?;
    if input.command_id.is_empty()
        || input.command_id.len() > 128
        || input.reason.trim().is_empty()
        || input.reason.len() > 2048
    {
        return Err(blocked(
            "Source review requires exact command and bounded reason",
        ));
    }
    super::cli_source_return::require_new_epoch_identity(conn, &input.command_id)?;
    require_subject(conn, &input.proposal)?;
    let stored:String=conn.query_row("SELECT proposal_json FROM workflow_board_cli_source_revision_proposals WHERE proposal_id=?1",[&input.proposal.proposal_id],|r|r.get(0)).map_err(sql)?;
    if stored != json(&input.proposal)? {
        return Err(blocked(
            "Source revision proposal differs from immutable record",
        ));
    }
    let mut result = Receipt {
        input: input.clone(),
        reviewed_by: actor.subject.into(),
        reviewed_at: now.into(),
        source_revision: None,
        mapping_receipt_id: None,
        receipt_digest: String::new(),
    };
    if input.decision == Decision::Accept {
        verify_source()?;
        result.source_revision = Some(SourceRef {
            epoch_id: input.command_id.clone(),
            subject_digest: hash(input)?,
            source_digest: input.proposal.proof.current_capture.source_digest.clone(),
        });
        result.mapping_receipt_id = Some(format!("source-review:{}", input.command_id));
    }
    result.receipt_digest = hash(&result)?;
    let card = input.proposal.proof.receipt.subject.card_id.as_str();
    conn.execute("INSERT INTO workflow_board_cli_source_reviews(command_id,proposal_id,card_id,actor_session,receipt_json) VALUES(?1,?2,?3,?4,?5)",params![input.command_id,input.proposal.proposal_id,card,actor.session,json(&result)?]).map_err(sql)?;
    if input.decision == Decision::Accept {
        conn.execute("INSERT INTO workflow_board_cli_source_epochs(card_id,review_command_id) VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET review_command_id=excluded.review_command_id,return_command_id=NULL",params![card,input.command_id]).map_err(sql)?;
        super::invalidate_spec_approval(conn, card, "Reviewed CLI source identity changed", now)?;
        let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
            .ok_or_else(|| blocked("CLI adoption missing"))?;
        super::cli_adoption_spec_mapping::confirm(
            conn,
            &super::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
                receipt_id: result
                    .mapping_receipt_id
                    .clone()
                    .ok_or_else(|| blocked("Mapping identity missing"))?,
                card_id: card.into(),
                expected_revision: i64::try_from(input.proposal.proof.card_revision)
                    .map_err(|_| blocked("Revision overflow"))?,
                expected_spec_digest: input.proposal.proof.spec_digest.clone(),
                expected_manifest_digest: super::cli_adoption_spec_mapping::manifest(&draft)?
                    .digest
                    .clone(),
                predecessor_receipt_id: super::cli_adoption_receipts::head(
                    conn,
                    card,
                    super::cli_adoption_receipts::Phase::Spec,
                )?
                .map(|r| r.input.receipt_id),
            },
            actor,
            now,
        )?;
    }
    if input.decision == Decision::Accept {
        verify_source()?;
    }
    tx.commit()?;
    Ok(result)
}

pub fn replay(
    conn: &Connection,
    input: &Review,
    actor: DecisionPrincipal<'_>,
) -> Result<Option<Receipt>> {
    let Some(row) = receipt(conn, &input.command_id)? else {
        return Ok(None);
    };
    let session: String = conn
        .query_row(
            "SELECT actor_session FROM workflow_board_cli_source_reviews WHERE command_id=?1",
            [&input.command_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let mut unsigned = row.clone();
    unsigned.receipt_digest.clear();
    if row.receipt_digest != hash(&unsigned)?
        || row.input != *input
        || row.reviewed_by != actor.subject
        || session != actor.session
    {
        return Err(blocked(
            "Source review replay differs from its immutable decision",
        ));
    }
    if input.decision == Decision::Accept
        && current_ref(conn, input.proposal.proof.receipt.subject.card_id.as_str())?
            != row.source_revision
    {
        return Err(blocked(
            "Source review replay cannot restore an older source epoch",
        ));
    }
    Ok(Some(row))
}
pub fn history(
    conn: &Connection,
    card: &str,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewHistory> {
    let mut stmt=conn.prepare("SELECT command_id FROM workflow_board_cli_source_reviews WHERE card_id=?1 ORDER BY rowid DESC LIMIT 21").map_err(sql)?;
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
            let row =
                receipt(conn, &id)?.ok_or_else(|| blocked("Source review history missing"))?;
            let mut unsigned = row.clone();
            unsigned.receipt_digest.clear();
            if row.receipt_digest != hash(&unsigned)?
                || row.input.command_id != id
                || row.input.proposal.proof.receipt.subject.card_id.as_str() != card
            {
                return Err(blocked("Source review history is malformed"));
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(
        legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewHistory {
            receipts,
            truncated,
        },
    )
}
