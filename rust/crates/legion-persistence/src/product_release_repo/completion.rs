use std::collections::BTreeSet;

use legion_contracts::workflow_board::product::ProductTargetRevision;
use legion_contracts::workflow_board::release::{
    ProductFinishConditionCompletion, ProductFinishConditionStatus, ProductReleaseCandidate,
    ProductReleaseObservationKind, ProductReleaseObservationResult, ProductReleaseSubjectKind,
    ProductTargetCompletion, ProductTargetCompletionStatus,
};
use rusqlite::Connection;

use super::{Result, get_accepted_product_baseline, invalid, latest_observation, real_passed};
#[path = "completion_history.rs"]
mod history;

pub(super) fn read_target_completion(
    conn: &Connection,
    project: &str,
    baseline_id: &str,
    candidate: Option<&ProductReleaseCandidate>,
) -> Result<ProductTargetCompletion> {
    let baseline = get_accepted_product_baseline(conn, project, baseline_id)?
        .ok_or_else(|| invalid("current accepted product baseline unavailable"))?;
    let previous = baseline
        .parent_baseline_id
        .as_deref()
        .map(|id| get_accepted_product_baseline(conn, project, id))
        .transpose()?
        .flatten();
    let history = history::read(
        conn,
        project,
        candidate.filter(|value| {
            value.baseline_id == baseline.baseline_id && value.baseline_digest == baseline.digest
        }),
    )?;
    let delivery_uncertain = super::delivery::list(conn, project)?
        .iter()
        .any(super::delivery::uncertain);
    let mut completion = evaluate_target(
        &baseline,
        previous.as_ref(),
        candidate,
        &history,
        delivery_uncertain,
    );
    completion.requirement_traceability = Some(super::traceability::read(
        conn, project, &baseline, candidate, None,
    )?);
    Ok(completion)
}

fn evaluate_target(
    baseline: &ProductTargetRevision,
    previous: Option<&ProductTargetRevision>,
    candidate: Option<&ProductReleaseCandidate>,
    history: &history::History,
    delivery_uncertain: bool,
) -> ProductTargetCompletion {
    let current = candidate.filter(|candidate| {
        candidate.baseline_current
            && candidate.baseline_id == baseline.baseline_id
            && candidate.baseline_digest == baseline.digest
    });
    let accepted: BTreeSet<_> = baseline
        .target
        .capabilities
        .iter()
        .map(|cap| &cap.id)
        .collect();
    let candidates: Vec<_> = current
        .into_iter()
        .chain(history.candidates.iter())
        .collect();
    let (delivered_capability_ids, verified_capability_ids, mut evidence_candidate_ids) =
        capability_proof(&candidates, delivery_uncertain);
    let remaining_capability_ids: Vec<_> = accepted
        .iter()
        .filter(|id| !verified_capability_ids.contains(id))
        .map(|id| (*id).clone())
        .collect();
    let finish_conditions: Vec<_> = baseline
        .target
        .finish_conditions
        .iter()
        .enumerate()
        .map(|(index, statement)| {
            combined_finish(
                index,
                statement,
                current,
                &candidates,
                &accepted,
                &mut evidence_candidate_ids,
            )
        })
        .collect();
    let (added_capability_ids, removed_capability_ids) = previous.map_or_else(
        || (Vec::new(), Vec::new()),
        |previous| {
            let prior: BTreeSet<_> = previous
                .target
                .capabilities
                .iter()
                .map(|cap| &cap.id)
                .collect();
            (
                accepted
                    .difference(&prior)
                    .map(|id| (*id).clone())
                    .collect(),
                prior
                    .difference(&accepted)
                    .map(|id| (*id).clone())
                    .collect(),
            )
        },
    );
    let complete = !accepted.is_empty()
        && !history.truncated
        && remaining_capability_ids.is_empty()
        && !finish_conditions.is_empty()
        && finish_conditions
            .iter()
            .all(|condition| condition.status == ProductFinishConditionStatus::Verified);
    ProductTargetCompletion {
        evidence_candidate_ids: evidence_candidate_ids.into_iter().collect(),
        evidence_truncated: history.truncated,
        status: if complete {
            ProductTargetCompletionStatus::Complete
        } else {
            ProductTargetCompletionStatus::Incomplete
        },
        baseline_id: baseline.baseline_id.clone(),
        baseline_digest: baseline.digest.clone(),
        candidate_id: current.map(|candidate| candidate.candidate_id.clone()),
        accepted_capability_count: accepted.len(),
        delivered_capability_ids,
        verified_capability_ids,
        remaining_capability_ids,
        previous_baseline_id: previous.map(|baseline| baseline.baseline_id.clone()),
        added_capability_ids,
        removed_capability_ids,
        finish_conditions,
        requirement_traceability: None,
    }
}

fn capability_proof(
    candidates: &[&ProductReleaseCandidate],
    delivery_uncertain: bool,
) -> (Vec<String>, Vec<String>, BTreeSet<String>) {
    let mut delivered = BTreeSet::new();
    let mut verified = BTreeSet::new();
    let mut evidence = BTreeSet::new();
    for candidate in candidates {
        let mut contributes = false;
        if !delivery_uncertain
            && candidate.delivery_constraints_ready
            && candidate.integration_verified
            && candidate.delivery_observed
        {
            for id in &candidate.content.capability_ids {
                contributes |= delivered.insert(id.clone());
            }
        }
        if candidate.scope_verified {
            for id in &candidate.content.capability_ids {
                contributes |= verified.insert(id.clone());
            }
        }
        if contributes {
            evidence.insert(candidate.candidate_id.clone());
        }
    }
    (
        delivered.into_iter().collect(),
        verified.into_iter().collect(),
        evidence,
    )
}

fn finish_condition(
    index: usize,
    statement: &str,
    candidate: Option<&ProductReleaseCandidate>,
) -> ProductFinishConditionCompletion {
    let id = (index + 1).to_string();
    let criterion = candidate.and_then(|candidate| {
        candidate
            .content
            .criteria
            .iter()
            .find(|criterion| {
                criterion.subject_kind == ProductReleaseSubjectKind::FinishCondition
                    && criterion.subject_id == id
            })
            .map(|criterion| (candidate, criterion))
    });
    let observation = criterion.and_then(|(candidate, criterion)| {
        latest_observation(
            candidate,
            ProductReleaseObservationKind::Verification,
            Some(&criterion.id),
        )
    });
    let status = match observation {
        Some(observation)
            if real_passed(observation)
                && criterion.is_some_and(|(candidate, criterion)| {
                    super::access::verification_current(candidate, criterion)
                }) =>
        {
            ProductFinishConditionStatus::Verified
        }
        Some(observation)
            if observation.input.result != ProductReleaseObservationResult::Pending =>
        {
            ProductFinishConditionStatus::Unverified
        }
        _ if criterion.is_some() => ProductFinishConditionStatus::Pending,
        _ => ProductFinishConditionStatus::MissingCriterion,
    };
    ProductFinishConditionCompletion {
        id,
        statement: statement.into(),
        status,
        observation_id: observation.map(|observation| observation.observation_id.clone()),
    }
}

fn combined_finish(
    index: usize,
    statement: &str,
    current: Option<&ProductReleaseCandidate>,
    candidates: &[&ProductReleaseCandidate],
    accepted: &BTreeSet<&String>,
    evidence_candidate_ids: &mut BTreeSet<String>,
) -> ProductFinishConditionCompletion {
    for candidate in candidates {
        if candidate.scope_verified
            && candidate.integration_verified
            && candidate.delivery_observed
            && accepted
                .iter()
                .all(|id| candidate.content.capability_ids.contains(id))
        {
            let condition = finish_condition(index, statement, Some(candidate));
            if condition.status == ProductFinishConditionStatus::Verified {
                evidence_candidate_ids.insert(candidate.candidate_id.clone());
                return condition;
            }
        }
    }
    let mut condition = finish_condition(index, statement, current);
    if condition.status == ProductFinishConditionStatus::Verified {
        condition.status = ProductFinishConditionStatus::Unverified;
    }
    condition
}
