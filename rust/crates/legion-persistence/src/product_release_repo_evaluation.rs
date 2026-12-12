use super::{
    Connection, ProductReleaseAccessStatus, ProductReleaseCandidate, ProductReleaseContent,
    ProductReleaseObservation, ProductReleaseObservationBoundary, ProductReleaseObservationKind,
    ProductReleaseObservationResult, ProductReleasePhase, ProductReleaseSubjectKind,
    ProductTargetContent, Result, access, delivery, native_check, params,
};

pub(super) fn evaluate(
    conn: &Connection,
    project: &str,
    out: &mut ProductReleaseCandidate,
    target: &ProductTargetContent,
) -> Result<()> {
    let mut pre = true;
    let mut all = true;
    let full_scope = includes_full_target(&out.content, target);
    if !out.baseline_current {
        out.blockers
            .push("Accepted product baseline changed".into());
        pre = false;
        all = false;
    }
    for id in &out.content.accepted_change_receipt_ids {
        if !receipt_current(conn, project, id)? {
            out.blockers
                .push(format!("Accepted change {id} is no longer current"));
            pre = false;
            all = false;
        }
    }
    for r in &target.requirements {
        if out.content.capability_ids.contains(&r.capability_id)
            && !out.content.criteria.iter().any(|x| {
                x.subject_kind == ProductReleaseSubjectKind::Requirement && x.subject_id == r.id
            })
        {
            out.blockers
                .push(format!("Missing requirement criterion: {}", r.id));
            pre = false;
            all = false;
        }
    }
    for j in &target.journeys {
        if journey_in_scope(&j.capability_ids, &out.content.capability_ids, full_scope) {
            if j.capability_ids
                .iter()
                .any(|id| !out.content.capability_ids.contains(id))
            {
                out.blockers
                    .push(format!("Journey {} crosses candidate scope", j.id));
                pre = false;
                all = false;
            }
            if !out.content.criteria.iter().any(|x| {
                x.subject_kind == ProductReleaseSubjectKind::Journey && x.subject_id == j.id
            }) {
                out.blockers
                    .push(format!("Missing integrated journey criterion: {}", j.id));
                pre = false;
                all = false;
            }
        }
    }
    out.integration_verified =
        latest_real_passed(out, ProductReleaseObservationKind::Integration, None);
    if !out.integration_verified {
        pre = false;
        all = false;
        out.blockers
            .push("Candidate inclusion lacks a real passing integration observation".into());
    }
    out.delivery_observed = out.observations.iter().any(|o| {
        o.input.kind == ProductReleaseObservationKind::Delivery
            && o.input.result == ProductReleaseObservationResult::Passed
            && o.input.boundary == ProductReleaseObservationBoundary::Real
    });
    let (criteria_pre_delivery_ready, all_criteria_verified) = evaluate_criteria(out);
    out.delivery_constraints_ready = pre;
    out.required_exception_criterion_ids = out
        .content
        .criteria
        .iter()
        .filter(|criterion| {
            out.baseline_current
                && criterion.phase == ProductReleasePhase::PreDelivery
                && criterion.subject_kind == ProductReleaseSubjectKind::Requirement
                && !criterion_verified(out, criterion)
                && target.requirements.iter().any(|requirement| {
                    requirement.id == criterion.subject_id
                        && requirement.allow_release_exception == Some(true)
                })
        })
        .map(|criterion| criterion.id.clone())
        .collect();
    out.remaining_capability_ids = target
        .capabilities
        .iter()
        .filter(|x| !out.content.capability_ids.contains(&x.id))
        .map(|x| x.id.clone())
        .collect();
    out.pre_delivery_ready = pre && criteria_pre_delivery_ready;
    let unresolved = reconcile_delivery_facts(conn, project, out)?;
    out.scope_verified = all && all_criteria_verified && out.delivery_observed && !unresolved;
    Ok(())
}

pub(super) fn evaluate_criteria(out: &mut ProductReleaseCandidate) -> (bool, bool) {
    let mut pre = true;
    let mut all = true;
    for criterion in &out.content.criteria {
        let dependency = access::dependency(out, criterion);
        let access_ready = dependency.as_ref().map_or(criterion.access_ready, |setup| {
            setup.status == ProductReleaseAccessStatus::Validated
        });
        out.access_dependencies.extend(dependency);
        let passed = criterion_verified(out, criterion);
        if !passed {
            all = false;
            out.blockers.push(format!(
                "Criterion {} lacks passing observation",
                criterion.id
            ));
            if criterion.phase == ProductReleasePhase::PreDelivery {
                pre = false;
            }
        }
        if !access_ready {
            pre = false;
            all = false;
            out.blockers
                .push(format!("Access setup required for {}", criterion.id));
        }
    }
    (pre, all)
}

pub(super) fn criterion_verified(
    candidate: &ProductReleaseCandidate,
    criterion: &legion_contracts::workflow_board::release::ProductReleaseCriterion,
) -> bool {
    latest_real_passed(
        candidate,
        ProductReleaseObservationKind::Verification,
        Some(&criterion.id),
    ) && access::verification_current(candidate, criterion)
        && native_check::criterion_receipt_current(candidate, criterion)
}

pub(super) fn reconcile_delivery_facts(
    conn: &Connection,
    project: &str,
    out: &mut ProductReleaseCandidate,
) -> Result<bool> {
    let operations = delivery::list(conn, project)?;
    let unresolved = operations.iter().any(delivery::uncertain);
    if managed_delivery_required(conn, project, &out.candidate_id)?
        || operations
            .iter()
            .any(|op| op.candidate_id == out.candidate_id)
    {
        out.delivery_observed=operations.iter().any(|op|op.candidate_id==out.candidate_id&&op.candidate_digest==out.digest&&op.status==legion_contracts::workflow_board::release::ProductReleaseDeliveryStatus::Delivered);
    }
    if unresolved {
        out.blockers
            .push("Unresolved manual delivery operation requires reconciliation".into());
    }
    Ok(unresolved)
}

pub(super) fn managed_delivery_required(
    conn: &Connection,
    project: &str,
    id: &str,
) -> Result<bool> {
    Ok(conn.query_row("SELECT managed_delivery_required FROM product_release_candidates WHERE project_id=?1 AND candidate_id=?2",params![project,id],|row|row.get(0))?)
}

pub(super) fn latest_real_passed(
    candidate: &ProductReleaseCandidate,
    kind: ProductReleaseObservationKind,
    criterion: Option<&str>,
) -> bool {
    latest_observation(candidate, kind, criterion).is_some_and(real_passed)
}

pub(super) fn latest_observation<'a>(
    candidate: &'a ProductReleaseCandidate,
    kind: ProductReleaseObservationKind,
    criterion: Option<&str>,
) -> Option<&'a ProductReleaseObservation> {
    candidate
        .observations
        .iter()
        .rev()
        .find(|o| o.input.kind == kind && o.input.criterion_id.as_deref() == criterion)
}

pub(super) fn real_passed(observation: &ProductReleaseObservation) -> bool {
    observation.input.result == ProductReleaseObservationResult::Passed
        && observation.input.boundary == ProductReleaseObservationBoundary::Real
}

pub(super) fn receipt_current(conn: &Connection, project: &str, id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_delivery_receipts r JOIN workflow_board_cards conn ON conn.card_id=r.card_id WHERE r.id=?1 AND conn.project_id=?2 AND conn.archived_at IS NULL AND r.status IN ('shipped','valid'))",params![id,project],|r|r.get(0))?)
}

pub(super) fn includes_full_target(
    content: &ProductReleaseContent,
    target: &ProductTargetContent,
) -> bool {
    !target.capabilities.is_empty()
        && target
            .capabilities
            .iter()
            .all(|capability| content.capability_ids.contains(&capability.id))
}

pub(super) fn journey_in_scope(
    capability_ids: &[String],
    candidate_ids: &[String],
    full_scope: bool,
) -> bool {
    if capability_ids.is_empty() {
        full_scope
    } else {
        capability_ids.iter().any(|id| candidate_ids.contains(id))
    }
}
