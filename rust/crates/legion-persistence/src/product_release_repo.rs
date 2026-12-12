//! Candidate scope is immutable; observations record facts without executing delivery.
#[path = "product_release_repo_evaluation.rs"]
mod evaluation;
use evaluation::{
    criterion_verified, evaluate, journey_in_scope, latest_observation, managed_delivery_required,
    real_passed, receipt_current,
};
#[path = "product_release_repo_commands.rs"]
mod commands;
use commands::validate_observation;
pub use commands::{
    apply_local_target_command_guarded, apply_release_command, apply_release_command_collected,
    apply_release_command_collected_guarded, replay_release_command,
};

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

#[derive(Clone, Copy)]
struct ReleaseApplyRoute<'a> {
    git_proof:
        Option<&'a legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof>,
    native_local: bool,
}
