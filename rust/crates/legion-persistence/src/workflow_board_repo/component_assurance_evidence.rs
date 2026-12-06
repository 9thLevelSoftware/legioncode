use super::{
    WorkflowBoardRepoError as Error, cli_component_assurance as store, types::CardRow,
    types_m2::AcEvidenceRow,
};
use rusqlite::{Connection, params};

type Result<T> = std::result::Result<T, Error>;

fn invalid(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}

fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "component_assurance_evidence",
        source,
    }
}

pub fn is_assurance_criterion(conn: &Connection, card: &str, criterion: &str) -> Result<bool> {
    let selection = super::method_catalog::selected(conn, card, criterion)?;
    Ok(store::current_bindings(conn, card)?.iter().any(|binding| {
        binding.input.subject.criterion_id == criterion
            && selection
                .as_ref()
                .is_none_or(|selected| selected.method_id == binding.input.subject.method_id)
    }))
}

pub fn has_bound_source(conn: &Connection, card: &str) -> Result<bool> {
    let Some(draft) = super::cli_adoption_spec_mapping::adoption(conn, card)? else {
        return Ok(false);
    };
    if store::current_bindings(conn, card)?.is_empty() {
        return Ok(false);
    }
    Ok(
        super::cli_adoption_assurance::require_supported(conn, card, &draft)
            .is_ok_and(|bound| bound.is_some()),
    )
}

pub fn begin(conn: &Connection, card: &CardRow, binding: &store::Binding, now: &str) -> Result<()> {
    let updated = conn.execute(
        "UPDATE workflow_board_ac_evidence SET status='pending', stale_reason=NULL, evidence_ref=NULL,
           evidence_digest=NULL, product_snapshot_digest=NULL, observation_note=NULL, observed_by=NULL,
           observed_at=NULL, observed_boundary=NULL, updated_at=?3
         WHERE card_id=?1 AND criterion_id=?2 AND method='automated' AND check_ids_json='[]'
           AND acceptance_procedure_json IS NULL AND command_argv_json IS NULL",
        params![card.card_id, binding.input.subject.criterion_id, now],
    ).map_err(sql)?;
    if updated != 1 {
        return Err(invalid(
            "The selected component assurance evidence projection is missing",
        ));
    }
    Ok(())
}

pub fn project(
    conn: &Connection,
    card: &CardRow,
    binding: &store::Binding,
    receipt: &store::Receipt,
    now: &str,
) -> Result<()> {
    let subject = &binding.input.subject;
    let outcome = receipt
        .outcome
        .as_ref()
        .ok_or_else(|| invalid("Assurance requires a settled native receipt"))?;
    if receipt.phase != store::Phase::Settled
        || receipt.input.card_id != card.card_id
        || receipt.input.subject.binding_digest != binding.binding_digest
    {
        return Err(invalid(
            "Assurance evidence does not belong to this approved criterion",
        ));
    }
    let status = match outcome.result {
        store::Verdict::Passed => "pass",
        store::Verdict::Failed => "fail",
        store::Verdict::Unavailable => "pending",
    };
    let updated = conn.execute(
        "UPDATE workflow_board_ac_evidence SET status=?3, stale_reason=NULL, evidence_ref=?4,
             evidence_digest=?5, product_snapshot_digest=?6, observation_note=?7, observed_by='component_assurance',
             observed_at=?8, updated_at=?8, observed_boundary='real'
         WHERE card_id=?1 AND criterion_id=?2 AND method='automated' AND check_ids_json='[]'
           AND acceptance_procedure_json IS NULL AND command_argv_json IS NULL",
        params![card.card_id, subject.criterion_id, status, receipt.input.claim_id, outcome.evidence_digest,
            card.product_snapshot_digest, outcome.note, now],
    ).map_err(sql)?;
    if updated != 1 {
        return Err(invalid(
            "The selected component assurance evidence projection is missing",
        ));
    }
    if status != "pending" {
        conn.execute(
            "UPDATE workflow_board_review_runs SET status='stale' WHERE card_id=?1 AND status='completed'",
            [&card.card_id],
        ).map_err(sql)?;
    }
    Ok(())
}

pub fn current_pass(
    conn: &Connection,
    card: &CardRow,
    binding: &store::Binding,
    evidence: &AcEvidenceRow,
) -> Result<Option<store::Receipt>> {
    let criterion = &binding.input.subject.criterion_id;
    if evidence.status != "pass"
        || &evidence.criterion_id != criterion
        || evidence.observed_by.as_deref() != Some("component_assurance")
        || evidence.observed_boundary.as_deref() != Some("real")
        || evidence.product_snapshot_digest != card.product_snapshot_digest
    {
        return Ok(None);
    }
    let Some(id) = &evidence.evidence_ref else {
        return Ok(None);
    };
    let Some(receipt) = store::get_receipt(conn, id)? else {
        return Ok(None);
    };
    let Some(selection) = super::method_catalog::selected(conn, &card.card_id, criterion)? else {
        return Ok(None);
    };
    let subject = &receipt.input.subject;
    let outcome = receipt.outcome.as_ref();
    if receipt.phase != store::Phase::Settled
        || receipt.input.card_id != card.card_id
        || subject.binding_digest != binding.binding_digest
        || subject.method_epoch != selection.selection_id
        || selection.method_id != binding.input.subject.method_id
        || subject.plan_approval_id != selection.plan_approval_id
        || Some(subject.native_plan_digest.as_str()) != card.plan_digest.as_deref()
        || outcome.is_none_or(|value| {
            value.result != store::Verdict::Passed
                || value.evidence_digest.is_none()
                || value.evidence_digest != evidence.evidence_digest
        })
        || store::has_claim_for_checkout(conn, &subject.checkout_digest)?
    {
        return Ok(None);
    }
    Ok(Some(receipt))
}

pub fn require_current_pass(
    conn: &Connection,
    card: &CardRow,
) -> Result<Vec<(store::Binding, store::Receipt)>> {
    let bindings = store::current_bindings(conn, &card.card_id)?;
    let mut results = Vec::new();
    let detail = super::get_card_planning_detail(conn, &card.card_id)?;
    for binding in bindings {
        if super::method_catalog::selected(
            conn,
            &card.card_id,
            &binding.input.subject.criterion_id,
        )?
        .is_some_and(|selection| selection.method_id != binding.input.subject.method_id)
        {
            continue;
        }
        let evidence = detail
            .ac_evidence
            .iter()
            .find(|entry| entry.criterion_id == binding.input.subject.criterion_id)
            .ok_or_else(|| invalid("Choose the approved Assurance method and run its validator"))?;
        let receipt = current_pass(conn, card, &binding, evidence)?.ok_or_else(|| {
            invalid("The approved Assurance method requires a current trusted pass")
        })?;
        results.push((binding, receipt));
    }
    Ok(results)
}
