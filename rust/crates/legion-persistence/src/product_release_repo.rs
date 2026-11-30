//! Candidate scope is immutable; observations record facts without executing delivery.
mod access;
mod completion;
mod delivery;
mod exceptions;
pub mod git_integration;
pub mod integration_ref_authority;
pub mod integration_ref_history;
pub mod integration_ref_journal;
pub mod native_check;
mod ongoing;
pub(crate) mod portability;
mod traceability;
use crate::product_target_repo::{ProductTargetError as Error, get_accepted_product_baseline};
use crate::workflow_board_repo::{WriteTx, invalidation_digests::compute_prefixed_sha256};
use legion_contracts::workflow_board::product::ProductTargetContent;
use legion_contracts::workflow_board::release::{
    ProductReleaseAcceptedChange, ProductReleaseAccessStatus, ProductReleaseAction,
    ProductReleaseCandidate, ProductReleaseCandidateHistory, ProductReleaseCandidateHistoryEntry,
    ProductReleaseCommandInput, ProductReleaseContent, ProductReleaseObservation,
    ProductReleaseObservationBoundary, ProductReleaseObservationInput,
    ProductReleaseObservationKind, ProductReleaseObservationResult, ProductReleasePhase,
    ProductReleaseSnapshot, ProductReleaseSubjectKind, ProductRequirementTraceability,
    WorkflowBoardGetRequirementTracePageInput,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::BTreeSet;
use uuid::Uuid;
type Result<T> = std::result::Result<T, Error>;
const RELEASE_HISTORY_LIMIT: usize = 20;
const RELEASE_HISTORY_QUERY_LIMIT: i64 = 21;
fn invalid(s: impl Into<String>) -> Error {
    Error::InvalidInput(s.into())
}
fn text(s: &str) -> Result<()> {
    if s.trim().is_empty() || s.len() > 131_072 {
        Err(invalid("release text must be nonempty and bounded"))
    } else {
        Ok(())
    }
}
fn digest(v: &impl Serialize) -> Result<String> {
    Ok(compute_prefixed_sha256(&serde_json::to_vec(v)?))
}
pub fn release_command_fingerprint(
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
) -> Result<String> {
    digest(&(input, actor, session))
}
fn baseline(conn: &Connection, project: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT accepted_baseline_id FROM product_target_state WHERE project_id=?1",
            [project],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}
pub fn get_release_revision(conn: &Connection, project: &str) -> Result<u64> {
    Ok(conn
        .query_row(
            "SELECT revision FROM product_release_state WHERE project_id=?1",
            [project],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}
pub use delivery::require_local_target_dispatch;

pub fn get_release(conn: &Connection, project: &str) -> Result<ProductReleaseSnapshot> {
    let tx = conn.unchecked_transaction()?;
    let result = read(&tx, project)?;
    tx.commit()?;
    Ok(result)
}

pub fn get_requirement_trace_page(
    conn: &Connection,
    request: &WorkflowBoardGetRequirementTracePageInput,
) -> Result<ProductRequirementTraceability> {
    let project = request.project_id.as_str();
    let tx = conn.unchecked_transaction()?;
    let current = baseline(&tx, project)?;
    if current.as_deref() != Some(request.expected_baseline_id.as_str()) {
        return Err(Error::BaselineConflict {
            expected_baseline_id: Some(request.expected_baseline_id.clone()),
            actual_baseline_id: current,
        });
    }
    let baseline = get_accepted_product_baseline(&tx, project, &request.expected_baseline_id)?
        .ok_or_else(|| invalid("current accepted product baseline unavailable"))?;
    let candidate = current_candidate_id(&tx, project)?
        .as_deref()
        .map(|id| read_candidate(&tx, project, id, Some(&baseline.baseline_id)))
        .transpose()?;
    let page = traceability::read(
        &tx,
        project,
        &baseline,
        candidate.as_ref(),
        Some(&request.after_requirement_id),
    )?;
    tx.commit()?;
    Ok(page)
}
fn eligible(conn: &Connection, project: &str) -> Result<Vec<ProductReleaseAcceptedChange>> {
    let mut statement = conn.prepare_cached(
        "SELECT receipt.id, card.card_id, card.title, receipt.product_snapshot_digest
         FROM workflow_board_delivery_receipts receipt
         JOIN workflow_board_cards card ON card.card_id = receipt.card_id
         WHERE card.project_id = ?1 AND card.archived_at IS NULL
           AND receipt.status IN ('shipped', 'valid')
         ORDER BY receipt.approved_at DESC, receipt.id LIMIT 500",
    )?;
    Ok(statement
        .query_map([project], |r| {
            Ok(ProductReleaseAcceptedChange {
                id: r.get(0)?,
                card_id: r.get(1)?,
                title: r.get(2)?,
                source_digest: r.get(3)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?)
}
fn current_candidate_id(conn: &Connection, project: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT current_candidate_id FROM product_release_state WHERE project_id=?1",
            [project],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn read(conn: &Connection, project: &str) -> Result<ProductReleaseSnapshot> {
    let current_baseline_id = baseline(conn, project)?;
    let id = current_candidate_id(conn, project)?;
    let current_candidate = id
        .as_deref()
        .map(|id| read_candidate(conn, project, id, current_baseline_id.as_deref()))
        .transpose()?;
    let candidate_history = candidate_history(conn, project, id.as_deref())?;
    let target_completion = current_baseline_id
        .as_deref()
        .map(|id| completion::read_target_completion(conn, project, id, current_candidate.as_ref()))
        .transpose()?;
    let (unresolved_native_check_claims, unresolved_native_check_claims_truncated) =
        native_check::unresolved_claims(conn, project)?;
    Ok(ProductReleaseSnapshot {
        unresolved_native_check_claims,
        unresolved_native_check_claims_truncated,
        project_id: project.into(),
        revision: get_release_revision(conn, project)?,
        current_baseline_id,
        current_candidate,
        candidate_history: Some(candidate_history),
        target_completion,
        eligible_accepted_changes: eligible(conn, project)?,
        delivery_operations: delivery::list(conn, project)?,
    })
}
fn candidate_history(
    conn: &Connection,
    project: &str,
    current_candidate_id: Option<&str>,
) -> Result<ProductReleaseCandidateHistory> {
    let mut statement = conn.prepare_cached(
        "SELECT candidate_id, digest, baseline_id, baseline_digest,
                json_extract(content_json, '$.title'),
                json_extract(content_json, '$.artifactIdentity'),
                json_extract(content_json, '$.sourceIdentity'),
                json_extract(content_json, '$.destination'),
                approved_by, approved_at
         FROM product_release_candidates
         WHERE project_id = ?1 AND (?2 IS NULL OR candidate_id <> ?2)
         ORDER BY approved_at DESC, candidate_id DESC LIMIT ?3",
    )?;
    let rows = statement
        .query_map(
            params![project, current_candidate_id, RELEASE_HISTORY_QUERY_LIMIT],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, String>(9)?,
                ))
            },
        )?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let truncated = rows.len() > RELEASE_HISTORY_LIMIT;
    let mut candidates = rows
        .into_iter()
        .take(RELEASE_HISTORY_LIMIT)
        .map(
            |(
                candidate_id,
                digest,
                baseline_id,
                baseline_digest,
                title,
                artifact_identity,
                source_identity,
                destination,
                approved_by,
                approved_at,
            )| {
                Ok(ProductReleaseCandidateHistoryEntry {
                    candidate_id,
                    digest,
                    baseline_id,
                    baseline_digest,
                    title,
                    artifact_identity,
                    source_identity,
                    destination,
                    approved_by,
                    approved_at,
                    historical_only: true,
                })
            },
        )
        .collect::<Result<Vec<_>>>()?;
    candidates.extend(portability::historical_candidates(conn, project)?);
    candidates.sort_unstable_by(|a, b| {
        (&b.approved_at, &b.candidate_id).cmp(&(&a.approved_at, &a.candidate_id))
    });
    let truncated = truncated || candidates.len() > RELEASE_HISTORY_LIMIT;
    candidates.truncate(RELEASE_HISTORY_LIMIT);
    Ok(ProductReleaseCandidateHistory {
        candidates,
        truncated,
    })
}
fn read_candidate(
    conn: &Connection,
    project: &str,
    id: &str,
    current: Option<&str>,
) -> Result<ProductReleaseCandidate> {
    let (digest_value,baseline_id,baseline_digest,content,actor,time):(String,String,String,String,String,String)=conn.query_row("SELECT digest,baseline_id,baseline_digest,content_json,approved_by,approved_at FROM product_release_candidates WHERE project_id=?1 AND candidate_id=?2",params![project,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
    let mut statement=conn.prepare_cached("SELECT observation_json FROM product_release_observations WHERE project_id=?1 AND candidate_id=?2 ORDER BY sequence")?;
    let observations = statement
        .query_map(params![project, id], |r| r.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?
        .iter()
        .map(|v| serde_json::from_str(v))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut out = ProductReleaseCandidate {
        native_check_receipts: native_check::list(conn, project, id)?,
        delivery_constraints_ready: false,
        required_exception_criterion_ids: Vec::new(),
        release_exceptions: exceptions::list(conn, project, id)?,
        candidate_id: id.into(),
        digest: digest_value,
        baseline_id,
        baseline_digest,
        baseline_current: false,
        content: serde_json::from_str(&content)?,
        approved_by: actor,
        approved_at: time,
        observations,
        integration_verified: false,
        pre_delivery_ready: false,
        delivery_observed: false,
        scope_verified: false,
        remaining_capability_ids: Vec::new(),
        blockers: Vec::new(),
        access_dependencies: Vec::new(),
    };
    out.baseline_current = current == Some(out.baseline_id.as_str());
    let target = get_accepted_product_baseline(conn, project, &out.baseline_id)?
        .ok_or_else(|| invalid("candidate baseline unavailable"))?;
    evaluate(conn, project, &mut out, &target.target)?;
    Ok(out)
}
fn evaluate(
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

fn evaluate_criteria(out: &mut ProductReleaseCandidate) -> (bool, bool) {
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
fn criterion_verified(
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
fn reconcile_delivery_facts(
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
fn managed_delivery_required(conn: &Connection, project: &str, id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT managed_delivery_required FROM product_release_candidates WHERE project_id=?1 AND candidate_id=?2",params![project,id],|row|row.get(0))?)
}
fn latest_real_passed(
    candidate: &ProductReleaseCandidate,
    kind: ProductReleaseObservationKind,
    criterion: Option<&str>,
) -> bool {
    latest_observation(candidate, kind, criterion).is_some_and(real_passed)
}
fn latest_observation<'a>(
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
fn real_passed(observation: &ProductReleaseObservation) -> bool {
    observation.input.result == ProductReleaseObservationResult::Passed
        && observation.input.boundary == ProductReleaseObservationBoundary::Real
}
fn receipt_current(conn: &Connection, project: &str, id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_delivery_receipts r JOIN workflow_board_cards conn ON conn.card_id=r.card_id WHERE r.id=?1 AND conn.project_id=?2 AND conn.archived_at IS NULL AND r.status IN ('shipped','valid'))",params![id,project],|r|r.get(0))?)
}

fn includes_full_target(content: &ProductReleaseContent, target: &ProductTargetContent) -> bool {
    !target.capabilities.is_empty()
        && target
            .capabilities
            .iter()
            .all(|capability| content.capability_ids.contains(&capability.id))
}

fn journey_in_scope(capability_ids: &[String], candidate_ids: &[String], full_scope: bool) -> bool {
    if capability_ids.is_empty() {
        full_scope
    } else {
        capability_ids.iter().any(|id| candidate_ids.contains(id))
    }
}

fn validate_content(
    conn: &Connection,
    project: &str,
    v: &ProductReleaseContent,
    target: &ProductTargetContent,
) -> Result<()> {
    for s in [
        &v.title,
        &v.artifact_identity,
        &v.source_identity,
        &v.destination,
    ] {
        text(s)?;
    }
    if v.accepted_change_receipt_ids.is_empty()
        || v.accepted_change_receipt_ids.len() > 500
        || v.capability_ids.is_empty()
        || v.criteria.is_empty()
        || v.criteria.len() > 500
        || serde_json::to_vec(v)?.len() > 1_048_576
    {
        return Err(invalid("candidate scope must be nonempty and bounded"));
    }
    let mut ids = BTreeSet::new();
    for id in &v.accepted_change_receipt_ids {
        if !ids.insert(id) || !receipt_current(conn, project, id)? {
            return Err(invalid(
                "accepted change receipt unavailable, duplicate, or stale",
            ));
        }
    }
    let mut ids = BTreeSet::new();
    for criterion in &v.criteria {
        native_check::validate_criterion(criterion, &v.source_identity)?;
        ongoing::validate_criterion(criterion)?;
        text(&criterion.id)?;
        text(&criterion.procedure)?;
        text(&criterion.expected_observation)?;
        if let Some(setup) = &criterion.access_setup {
            access::validate_setup(setup)?;
        }
        if !ids.insert(&criterion.id) {
            return Err(invalid("duplicate criterion"));
        }
    }
    validate_candidate_scope(
        target,
        &v.capability_ids,
        v.criteria
            .iter()
            .map(|criterion| (criterion.subject_kind, criterion.subject_id.as_str())),
    )
}

fn validate_candidate_scope<'a>(
    target: &ProductTargetContent,
    capability_ids: &[String],
    subjects: impl IntoIterator<Item = (ProductReleaseSubjectKind, &'a str)>,
) -> Result<()> {
    let mut ids = BTreeSet::new();
    for id in capability_ids {
        if !ids.insert(id) || !target.capabilities.iter().any(|x| &x.id == id) {
            return Err(invalid("invalid capability scope"));
        }
    }
    let mut finish_conditions = BTreeSet::new();
    let full_scope = capability_ids.len() == target.capabilities.len();
    for (kind, subject_id) in subjects {
        let valid = match kind {
            ProductReleaseSubjectKind::Journey => target.journeys.iter().any(|j| {
                j.id == subject_id
                    && journey_in_scope(&j.capability_ids, capability_ids, full_scope)
            }),
            ProductReleaseSubjectKind::Requirement => target
                .requirements
                .iter()
                .any(|r| r.id == subject_id && capability_ids.contains(&r.capability_id)),
            ProductReleaseSubjectKind::FinishCondition => {
                full_scope
                    && subject_id.parse::<usize>().is_ok_and(|position| {
                        (1..=target.finish_conditions.len()).contains(&position)
                            && position.to_string() == subject_id
                            && finish_conditions.insert(position)
                    })
            }
        };
        if !valid {
            return Err(invalid(
                "criterion subject is outside accepted candidate scope",
            ));
        }
    }
    Ok(())
}
pub fn apply_release_command(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_collected(conn, input, actor, session, now, None)
}
pub fn replay_release_command(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
) -> Result<Option<ProductReleaseSnapshot>> {
    let request = digest(&(input, actor, session))?;
    let row=conn.query_row("SELECT request_digest,response_json FROM product_release_command_receipts WHERE project_id=?1 AND command_id=?2",params![input.project_id.as_str(),input.command_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
    row.map(|(prior, response)| {
        if prior != request {
            return Err(Error::CommandConflict {
                command_id: input.command_id.clone(),
            });
        }
        Ok(serde_json::from_str(&response)?)
    })
    .transpose()
}
pub fn apply_release_command_collected(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    git_proof: Option<
        &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
    >,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_collected_guarded(
        conn,
        input,
        actor,
        session,
        now,
        git_proof,
        &|_| Ok(()),
    )
}
pub fn apply_release_command_collected_guarded(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    git_proof: Option<
        &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
    >,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_route(
        conn,
        input,
        actor,
        session,
        now,
        ReleaseApplyRoute {
            git_proof,
            native_local: false,
        },
        guard,
    )
}
#[derive(Clone, Copy)]
struct ReleaseApplyRoute<'a> {
    git_proof:
        Option<&'a legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof>,
    native_local: bool,
}
pub fn apply_local_target_command_guarded(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    if !matches!(
        input.action,
        ProductReleaseAction::StartDelivery { .. }
            | ProductReleaseAction::RecordDeliveryOutcome { .. }
    ) {
        return Err(invalid(
            "Native local target route only starts or reconciles its exact operation",
        ));
    }
    apply_release_command_route(
        conn,
        input,
        actor,
        session,
        now,
        ReleaseApplyRoute {
            git_proof: None,
            native_local: true,
        },
        guard,
    )
}
fn apply_release_command_route(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    route: ReleaseApplyRoute<'_>,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    let git_proof = route.git_proof;
    for s in [&input.command_id, actor, session, now] {
        text(s)?;
    }
    let request = digest(&(input, actor, session))?;
    let project = input.project_id.as_str();
    let tx = WriteTx::begin(conn)?;
    if let Some(replayed) = replay_release_command(conn, input, actor, session)? {
        return Ok(replayed);
    }
    guard(conn)?;
    let revision = get_release_revision(conn, project)?;
    if revision != input.expected_revision {
        return Err(Error::RevisionConflict {
            expected_revision: input.expected_revision,
            actual_revision: revision,
        });
    }
    let baseline = baseline(conn, project)?;
    if baseline != input.expected_baseline_id {
        return Err(Error::BaselineConflict {
            expected_baseline_id: input.expected_baseline_id.clone(),
            actual_baseline_id: baseline,
        });
    }
    let baseline_id = baseline.ok_or_else(|| invalid("accepted product baseline required"))?;
    git_integration::validate_collected(conn, input, git_proof)?;
    match &input.action {
        ProductReleaseAction::CreateCandidate { content } => {
            let target = get_accepted_product_baseline(conn, project, &baseline_id)?
                .ok_or_else(|| invalid("accepted baseline unavailable"))?;
            validate_content(conn, project, content, &target.target)?;
            delivery::supersede(conn, project)?;
            let id = format!("release-{}", Uuid::new_v4().simple());
            let digest_value = digest(&(&baseline_id, &target.digest, content))?;
            conn.execute("INSERT INTO product_release_candidates(project_id,candidate_id,digest,baseline_id,baseline_digest,content_json,approved_by,approved_at,managed_delivery_required) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1)",params![project,id,digest_value,baseline_id,target.digest,serde_json::to_string(content)?,actor,now])?;
            conn.execute("INSERT INTO product_release_state(project_id,revision,current_candidate_id) VALUES(?1,?2,?3) ON CONFLICT(project_id) DO UPDATE SET revision=excluded.revision,current_candidate_id=excluded.current_candidate_id",params![project,revision+1,id])?;
        }
        ProductReleaseAction::RecordObservation {
            candidate_id,
            candidate_digest,
            observation,
        } => {
            let snapshot = read(conn, project)?;
            let candidate = snapshot
                .current_candidate
                .ok_or_else(|| invalid("no current candidate"))?;
            if candidate.candidate_id != *candidate_id
                || candidate.digest != *candidate_digest
                || !candidate.baseline_current
            {
                return Err(invalid("candidate identity or baseline is stale"));
            }
            if observation.kind == ProductReleaseObservationKind::Integration {
                for receipt in &candidate.content.accepted_change_receipt_ids {
                    if !receipt_current(conn, project, receipt)? {
                        return Err(invalid(
                            "integration requires current accepted change receipts",
                        ));
                    }
                }
            }
            if observation.kind == ProductReleaseObservationKind::Delivery
                && managed_delivery_required(conn, project, candidate_id)?
            {
                return Err(invalid(
                    "this candidate requires an authorized managed manual delivery operation",
                ));
            }
            native_check::validate_observation(conn, project, &candidate, observation)?;
            validate_observation(&candidate, observation)?;
            ongoing::validate_observation(conn, project, &candidate, observation, now)?;
            let record = ProductReleaseObservation {
                git_integration_proof: git_proof.cloned(),
                observation_id: format!("observation-{}", Uuid::new_v4().simple()),
                input: observation.clone(),
                observed_by: actor.into(),
                observed_at: now.into(),
            };
            conn.execute("INSERT INTO product_release_observations(project_id,candidate_id,sequence,observation_json) VALUES(?1,?2,?3,?4)",params![project,candidate_id,revision+1,serde_json::to_string(&record)?])?;
            conn.execute(
                "UPDATE product_release_state SET revision=revision+1 WHERE project_id=?1",
                [project],
            )?;
        }
        action @ (ProductReleaseAction::AuthorizeException { .. }
        | ProductReleaseAction::RevokeException { .. }) => {
            exceptions::apply(conn, project, action, actor, session, now, revision)?;
        }
        action => {
            delivery::require_local_route(conn, project, action, route.native_local)?;
            delivery::apply(conn, project, action, actor, session, now, revision)?;
        }
    }
    let result = read(conn, project)?;
    conn.execute("INSERT INTO product_release_command_receipts(project_id,command_id,request_digest,response_json) VALUES(?1,?2,?3,?4)",params![project,input.command_id,request,serde_json::to_string(&result)?])?;
    tx.commit()?;
    Ok(result)
}
fn validate_observation(
    candidate: &ProductReleaseCandidate,
    o: &ProductReleaseObservationInput,
) -> Result<()> {
    if o.kind != ProductReleaseObservationKind::Verification
        && matches!(
            o.result,
            ProductReleaseObservationResult::Error | ProductReleaseObservationResult::Inconclusive
        )
    {
        return Err(invalid(
            "procedure error and inconclusive are verification-only results",
        ));
    }
    if candidate.observations.len() >= 100 {
        return Err(invalid(
            "candidate observation limit reached; create a new candidate",
        ));
    }
    for s in [
        &o.artifact_identity,
        &o.source_identity,
        &o.destination,
        &o.procedure,
        &o.observation_summary,
        &o.limitations,
    ] {
        text(s)?;
    }
    if serde_json::to_vec(o)?.len() > 16_384 {
        return Err(invalid("observation exceeds bound"));
    }
    if o.artifact_identity != candidate.content.artifact_identity
        || o.source_identity != candidate.content.source_identity
        || o.destination != candidate.content.destination
    {
        return Err(invalid(
            "observed artifact/source/destination differs from candidate",
        ));
    }
    if o.kind != ProductReleaseObservationKind::Integration && !o.integrated_receipt_ids.is_empty()
    {
        return Err(invalid(
            "only integration observations declare included receipts",
        ));
    }
    match o.kind {
        ProductReleaseObservationKind::AccessValidation => {
            access::validate_observation(candidate, o)?;
        }
        ProductReleaseObservationKind::Integration => {
            if o.criterion_id.is_some() {
                return Err(invalid(
                    "integration observation cannot satisfy a criterion",
                ));
            }
            let actual: BTreeSet<_> = o.integrated_receipt_ids.iter().collect();
            let expected: BTreeSet<_> = candidate
                .content
                .accepted_change_receipt_ids
                .iter()
                .collect();
            if actual.len() != o.integrated_receipt_ids.len() || actual != expected {
                return Err(invalid(
                    "integration must observe the exact candidate receipt set",
                ));
            }
        }
        ProductReleaseObservationKind::Delivery => {
            if o.criterion_id.is_some() {
                return Err(invalid("delivery fact cannot satisfy a criterion"));
            }
        }
        ProductReleaseObservationKind::Verification => {
            let criterion = candidate
                .content
                .criteria
                .iter()
                .find(|x| Some(&x.id) == o.criterion_id.as_ref())
                .ok_or_else(|| invalid("unknown criterion"))?;
            if o.procedure != criterion.procedure {
                return Err(invalid(
                    "verification procedure differs from the approved criterion",
                ));
            }
            if criterion.access_setup.is_some() && !access::validated(candidate, criterion) {
                return Err(invalid(
                    "verification requires a real passing access validation",
                ));
            }
            if criterion.phase == ProductReleasePhase::PostDelivery && !candidate.delivery_observed
            {
                return Err(invalid(
                    "post-delivery verification requires observed delivery",
                ));
            }
        }
    }
    Ok(())
}
