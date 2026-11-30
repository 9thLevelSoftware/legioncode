use super::{
    Result, baseline, digest, get_accepted_product_baseline, invalid, read_candidate, text,
};
use legion_contracts::workflow_board::release::{
    ProductReleaseAccessStatus, ProductReleaseAction, ProductReleaseCandidate,
    ProductReleaseException, ProductReleasePhase, ProductReleaseSubjectKind,
};
use rusqlite::{Connection, params};
use uuid::Uuid;

pub(super) fn list(
    conn: &Connection,
    project: &str,
    candidate: &str,
) -> Result<Vec<ProductReleaseException>> {
    let mut query=conn.prepare_cached("SELECT exception_json FROM product_release_exceptions WHERE project_id=?1 AND candidate_id=?2 ORDER BY sequence,exception_id LIMIT 101")?;
    let rows = query
        .query_map(params![project, candidate], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 100 {
        return Err(invalid("release exception history exceeds bound"));
    }
    let records: Vec<ProductReleaseException> = rows
        .iter()
        .map(|row| serde_json::from_str(row))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for record in &records {
        let mut definition = record.clone();
        definition.digest.clear();
        definition.revoked_by = None;
        definition.revoked_session = None;
        definition.revoked_at = None;
        if record.candidate_id != candidate
            || digest(&definition)? != record.digest
            || record.revoked_at.is_some() != record.revoked_by.is_some()
            || record.revoked_at.is_some() != record.revoked_session.is_some()
        {
            return Err(invalid(
                "release exception identity or revocation provenance is malformed",
            ));
        }
    }
    Ok(records)
}

pub(super) fn eligible_ids(
    candidate: &ProductReleaseCandidate,
    operation: &str,
) -> Result<Vec<String>> {
    if !candidate.delivery_constraints_ready {
        return Err(invalid(
            "delivery requires current baseline, accepted change receipts, scope and integration",
        ));
    }
    let mut ids = Vec::new();
    for criterion in &candidate.content.criteria {
        let access = super::access::dependency(candidate, criterion)
            .map_or(criterion.access_ready, |value| {
                value.status == ProductReleaseAccessStatus::Validated
            });
        if !access {
            return Err(invalid("release exceptions cannot waive access setup"));
        }
        if criterion.phase != ProductReleasePhase::PreDelivery
            || super::criterion_verified(candidate, criterion)
        {
            continue;
        }
        if super::latest_observation(
            candidate,
            super::ProductReleaseObservationKind::Verification,
            Some(&criterion.id),
        )
        .is_some_and(|observation| {
            matches!(
                observation.input.result,
                super::ProductReleaseObservationResult::Error
                    | super::ProductReleaseObservationResult::Inconclusive
            )
        }) {
            return Err(invalid(
                "procedure error or inconclusive verification cannot be waived by a release exception",
            ));
        }
        let matches: Vec<_> = candidate
            .release_exceptions
            .iter()
            .filter(|value| {
                value.revoked_at.is_none()
                    && value.candidate_id == candidate.candidate_id
                    && value.candidate_digest == candidate.digest
                    && value.baseline_id == candidate.baseline_id
                    && value.baseline_digest == candidate.baseline_digest
                    && value.criterion_id == criterion.id
                    && value.requirement_id == criterion.subject_id
                    && criterion.subject_kind == ProductReleaseSubjectKind::Requirement
                    && value.operation == operation
            })
            .collect();
        if matches.len() != 1 {
            return Err(invalid(format!(
                "unmet criterion {} lacks an exact active authorized requirement exception",
                criterion.id
            )));
        }
        ids.push(matches[0].exception_id.clone());
    }
    ids.sort();
    Ok(ids)
}

pub(super) fn apply(
    conn: &Connection,
    project: &str,
    action: &ProductReleaseAction,
    actor: &str,
    session: &str,
    now: &str,
    revision: u64,
) -> Result<()> {
    match action {
        action @ ProductReleaseAction::AuthorizeException { .. } => {
            authorize(conn, project, action, actor, session, now, revision)?;
        }
        ProductReleaseAction::RevokeException {
            exception_id,
            exception_digest,
        } => {
            revoke(
                conn,
                project,
                exception_id,
                exception_digest,
                actor,
                session,
                now,
            )?;
        }
        _ => return Err(invalid("not a release exception command")),
    }
    conn.execute(
        "UPDATE product_release_state SET revision=revision+1 WHERE project_id=?1",
        [project],
    )?;
    Ok(())
}

fn validate_requirement_permission(
    conn: &Connection,
    project: &str,
    candidate: &ProductReleaseCandidate,
    requirement_id: &str,
    criterion_id: &str,
) -> Result<()> {
    let target = get_accepted_product_baseline(conn, project, &candidate.baseline_id)?
        .ok_or_else(|| invalid("accepted baseline unavailable"))?;
    if !target.target.requirements.iter().any(|requirement| {
        requirement.id == requirement_id && requirement.allow_release_exception == Some(true)
    }) {
        return Err(invalid(
            "accepted requirement does not explicitly allow a release exception",
        ));
    }
    if !candidate.content.criteria.iter().any(|criterion| {
        criterion.id == criterion_id
            && criterion.subject_kind == ProductReleaseSubjectKind::Requirement
            && criterion.subject_id == requirement_id
            && criterion.phase == ProductReleasePhase::PreDelivery
    }) {
        return Err(invalid(
            "exception must bind the exact pre-delivery requirement criterion",
        ));
    }
    Ok(())
}

fn revoke(
    conn: &Connection,
    project: &str,
    exception_id: &str,
    exception_digest: &str,
    actor: &str,
    session: &str,
    now: &str,
) -> Result<()> {
    let value:String=conn.query_row("SELECT exception_json FROM product_release_exceptions WHERE project_id=?1 AND exception_id=?2",params![project,exception_id],|row|row.get(0))?;
    let mut record: ProductReleaseException = serde_json::from_str(&value)?;
    if record.digest != exception_digest || record.revoked_at.is_some() {
        return Err(invalid("exception identity changed or is already revoked"));
    }
    record.revoked_by = Some(actor.into());
    record.revoked_session = Some(session.into());
    record.revoked_at = Some(now.into());
    conn.execute("UPDATE product_release_exceptions SET exception_json=?3 WHERE project_id=?1 AND exception_id=?2",params![project,exception_id,serde_json::to_string(&record)?])?;
    Ok(())
}

fn authorize(
    conn: &Connection,
    project: &str,
    action: &ProductReleaseAction,
    actor: &str,
    session: &str,
    now: &str,
    revision: u64,
) -> Result<()> {
    let ProductReleaseAction::AuthorizeException {
        candidate_id,
        candidate_digest,
        requirement_id,
        criterion_id,
        operation,
        reason,
        consequences,
        owner,
        revisit_condition,
        compensating_measures,
    } = action
    else {
        return Err(invalid("not an exception authorization"));
    };

    for value in [
        candidate_id,
        candidate_digest,
        requirement_id,
        criterion_id,
        operation,
        reason,
        consequences,
        owner,
        revisit_condition,
    ]
    .into_iter()
    .chain(compensating_measures.iter())
    {
        text(value)?;
        if value.len() > 8192 {
            return Err(invalid("exception fields exceed 8192 bytes"));
        }
    }
    let current_id = super::current_candidate_id(conn, project)?
        .ok_or_else(|| invalid("current candidate required"))?;
    let candidate = read_candidate(
        conn,
        project,
        &current_id,
        baseline(conn, project)?.as_deref(),
    )?;
    if current_id != *candidate_id
        || candidate.digest != *candidate_digest
        || !candidate.baseline_current
    {
        return Err(invalid("release exception candidate or baseline is stale"));
    }
    validate_requirement_permission(conn, project, &candidate, requirement_id, criterion_id)?;
    if candidate.release_exceptions.len() >= 100
        || candidate.release_exceptions.iter().any(|value| {
            value.revoked_at.is_none()
                && value.criterion_id == *criterion_id
                && value.operation == *operation
        })
    {
        return Err(invalid(
            "exception history is full or an active exception already binds this criterion and operation",
        ));
    }
    let mut record = ProductReleaseException {
        exception_id: format!("exception-{}", Uuid::new_v4().simple()),
        digest: String::new(),
        candidate_id: candidate_id.clone(),
        candidate_digest: candidate_digest.clone(),
        baseline_id: candidate.baseline_id,
        baseline_digest: candidate.baseline_digest,
        requirement_id: requirement_id.clone(),
        criterion_id: criterion_id.clone(),
        operation: operation.clone(),
        reason: reason.clone(),
        consequences: consequences.clone(),
        owner: owner.clone(),
        revisit_condition: revisit_condition.clone(),
        compensating_measures: compensating_measures.clone(),
        authorized_by: actor.into(),
        authorized_session: session.into(),
        authorized_at: now.into(),
        revoked_by: None,
        revoked_session: None,
        revoked_at: None,
    };
    record.digest = digest(&record)?;
    conn.execute("INSERT INTO product_release_exceptions(project_id,exception_id,candidate_id,sequence,exception_json) VALUES(?1,?2,?3,?4,?5)",params![project,record.exception_id,record.candidate_id,revision+1,serde_json::to_string(&record)?])?;
    Ok(())
}
