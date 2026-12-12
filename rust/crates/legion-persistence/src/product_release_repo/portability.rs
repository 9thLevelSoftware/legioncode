//! Replayable release manifests, quarantined from all live release state.

#[path = "portability_records.rs"]
mod records;
use records::{
    read_archive, read_change, read_exceptions, read_observations, read_operations,
    validate_exception_evidence,
};

use std::collections::BTreeSet;

use legion_contracts::workflow_board::release::{
    ProductReleaseCandidateHistoryEntry, ProductReleaseContent, ProductReleaseDeliveryOperation,
    ProductReleaseDeliveryOutcomeKind, ProductReleaseDeliveryStatus, ProductReleaseObservation,
    ProductReleaseObservationBoundary, ProductReleaseObservationKind,
    ProductReleaseObservationResult, ProductReleasePhase, ProductReleaseSubjectKind,
};
use rusqlite::{Connection, OptionalExtension as _, Params, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{
    Result, digest, get_accepted_product_baseline, invalid, text, validate_candidate_scope,
};

const MAX_CANDIDATES: usize = 64;
const MAX_RECORDS_PER_CANDIDATE: usize = 512;
const MAX_ARCHIVE_BYTES: usize = 2 * 1024 * 1024;
const OMITTED: [&str; 4] = [
    "rawEvidenceArtifacts",
    "executionLogs",
    "operatorFreeText",
    "liveAuthority",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableReleaseEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    integration_ref_history: Option<legion_contracts::workflow_board::ProductIntegrationRefHistory>,
    omitted: Vec<String>,
    candidates: Vec<CandidateEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CandidateEvidence {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    release_exceptions: Vec<ExceptionEvidence>,
    source_project_id: String,
    candidate_id: String,
    digest: String,
    baseline_id: String,
    baseline_digest: String,
    artifact_identity_digest: String,
    source_identity_digest: String,
    destination_digest: String,
    approved_by: String,
    approved_at: String,
    capability_ids: Vec<String>,
    criteria: Vec<CriterionEvidence>,
    accepted_changes: Vec<AcceptedChangeEvidence>,
    observations: Vec<ObservationEvidence>,
    operations: Vec<OperationEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CriterionEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observation_window_seconds: Option<u64>,
    id: String,
    subject_kind: ProductReleaseSubjectKind,
    subject_id: String,
    phase: ProductReleasePhase,
    definition_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AcceptedChangeEvidence {
    receipt_id: String,
    source: Option<ChangeReceiptEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangeReceiptEvidence {
    card_id: String,
    source_snapshot_digest: String,
    status: String,
    approved_by: String,
    approved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ObservationEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observation_window:
        Option<legion_contracts::workflow_board::release::ProductReleaseObservationWindow>,
    observation_id: String,
    kind: ProductReleaseObservationKind,
    criterion_id: Option<String>,
    integrated_receipt_ids: Vec<String>,
    result: ProductReleaseObservationResult,
    boundary: ProductReleaseObservationBoundary,
    observed_by: String,
    observed_at: String,
    payload_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OperationEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    operation_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    exception_ids: Vec<String>,
    operation_id: String,
    digest: String,
    status: ProductReleaseDeliveryStatus,
    authorized_by: String,
    authorized_at: String,
    started_by: Option<String>,
    started_at: Option<String>,
    outcomes: Vec<OutcomeEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExceptionEvidence {
    exception_id: String,
    digest: String,
    requirement_id: String,
    criterion_id: String,
    operation_digest: String,
    authorized_by: String,
    authorized_session: String,
    authorized_at: String,
    revoked_by: Option<String>,
    revoked_session: Option<String>,
    revoked_at: Option<String>,
    payload_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OutcomeEvidence {
    sequence: u64,
    outcome: ProductReleaseDeliveryOutcomeKind,
    observed_by: String,
    observed_at: String,
    payload_digest: String,
}

pub(crate) fn export(conn: &Connection, project: &str) -> Result<Option<PortableReleaseEvidence>> {
    let mut archive = read_archive(conn, project)?.unwrap_or_else(|| PortableReleaseEvidence {
        integration_ref_history: None,
        omitted: OMITTED.map(str::to_owned).to_vec(),
        candidates: Vec::new(),
    });
    let mut statement = conn.prepare_cached(
        "SELECT candidate_id, digest, baseline_id, baseline_digest, content_json, approved_by, approved_at
         FROM product_release_candidates WHERE project_id = ?1 ORDER BY candidate_id LIMIT ?2",
    )?;
    let mut rows = statement.query(params![project, MAX_CANDIDATES + 1])?;
    while let Some(row) = rows.next()? {
        if archive.candidates.len() >= MAX_CANDIDATES {
            return Err(invalid(
                "release evidence candidate count exceeds the portable bound",
            ));
        }
        let id: String = row.get(0)?;
        let candidate_digest: String = row.get(1)?;
        let baseline_id: String = row.get(2)?;
        let baseline_digest: String = row.get(3)?;
        let content_json: String = row.get(4)?;
        let content: ProductReleaseContent = serde_json::from_str(&content_json)?;
        if digest(&(&baseline_id, &baseline_digest, &content))? != candidate_digest {
            return Err(invalid("release candidate content has a mismatched digest"));
        }
        archive.candidates.push(CandidateEvidence {
            release_exceptions: read_exceptions(conn, project, &id)?,
            source_project_id: project.to_owned(),
            candidate_id: id.clone(),
            digest: candidate_digest.clone(),
            baseline_id,
            baseline_digest,
            artifact_identity_digest: digest(&content.artifact_identity)?,
            source_identity_digest: digest(&content.source_identity)?,
            destination_digest: digest(&content.destination)?,
            approved_by: row.get(5)?,
            approved_at: row.get(6)?,
            capability_ids: content.capability_ids,
            criteria: content
                .criteria
                .into_iter()
                .map(|criterion| {
                    Ok(CriterionEvidence {
                        observation_window_seconds: criterion.observation_window_seconds,
                        definition_digest: digest(&criterion)?,
                        id: criterion.id,
                        subject_kind: criterion.subject_kind,
                        subject_id: criterion.subject_id,
                        phase: criterion.phase,
                    })
                })
                .collect::<Result<_>>()?,
            accepted_changes: content
                .accepted_change_receipt_ids
                .into_iter()
                .map(|receipt| read_change(conn, project, receipt))
                .collect::<Result<_>>()?,
            observations: read_observations(conn, project, &id)?,
            operations: read_operations(conn, project, &id, &candidate_digest)?,
        });
    }
    super::integration_ref_history::append(conn, project, &mut archive.integration_ref_history)?;
    if archive.candidates.is_empty() && archive.integration_ref_history.is_none() {
        return Ok(None);
    }
    archive.candidates.sort_unstable_by(|a, b| {
        (&a.source_project_id, &a.candidate_id).cmp(&(&b.source_project_id, &b.candidate_id))
    });
    validate(conn, project, &archive)?;
    Ok(Some(archive))
}

pub(crate) fn restore(
    conn: &Connection,
    project: &str,
    manifest: &PortableReleaseEvidence,
) -> Result<()> {
    validate(conn, project, manifest)?;
    conn.execute(
        "INSERT INTO product_release_evidence_archives (project_id, manifest_json) VALUES (?1, ?2)",
        params![project, serde_json::to_string(manifest)?],
    )?;
    Ok(())
}

pub(super) fn historical_candidates(
    conn: &Connection,
    project: &str,
) -> Result<Vec<ProductReleaseCandidateHistoryEntry>> {
    let Some(archive) = read_archive(conn, project)? else {
        return Ok(Vec::new());
    };
    Ok(archive
        .candidates
        .into_iter()
        .map(|entry| ProductReleaseCandidateHistoryEntry {
            title: entry.candidate_id.clone(),
            candidate_id: entry.candidate_id,
            digest: entry.digest,
            baseline_id: entry.baseline_id,
            baseline_digest: entry.baseline_digest,
            artifact_identity: entry.artifact_identity_digest,
            source_identity: entry.source_identity_digest,
            destination: entry.destination_digest,
            approved_by: entry.approved_by,
            approved_at: entry.approved_at,
            historical_only: true,
        })
        .collect())
}

impl PortableReleaseEvidence {
    pub(crate) fn has_integration_ref_history(&self) -> bool {
        self.integration_ref_history.is_some()
    }
}
pub(super) fn historical_integration_refs(
    conn: &Connection,
    project: &str,
) -> Result<Option<legion_contracts::workflow_board::ProductIntegrationRefHistory>> {
    let history = read_archive(conn, project)?.and_then(|archive| archive.integration_ref_history);
    if let Some(history) = &history {
        super::integration_ref_history::validate(conn, project, history)?;
    }
    Ok(history)
}

fn validate(conn: &Connection, project: &str, archive: &PortableReleaseEvidence) -> Result<()> {
    if archive.omitted != OMITTED
        || (archive.candidates.is_empty() && archive.integration_ref_history.is_none())
        || archive.candidates.len() > MAX_CANDIDATES
        || serde_json::to_vec(archive)?.len() > MAX_ARCHIVE_BYTES
    {
        return Err(invalid("invalid portable release evidence scope or size"));
    }
    if let Some(history) = &archive.integration_ref_history {
        super::integration_ref_history::validate(conn, project, history)?;
    }
    let mut ids = BTreeSet::new();
    for candidate in &archive.candidates {
        if !ids.insert(&candidate.candidate_id) {
            return Err(invalid("duplicate historical release candidate"));
        }
        let baseline = get_accepted_product_baseline(conn, project, &candidate.baseline_id)?
            .filter(|baseline| baseline.digest == candidate.baseline_digest)
            .ok_or_else(|| {
                invalid("historical release candidate has no exact accepted baseline")
            })?;
        candidate.validate()?;
        validate_exception_evidence(candidate, &baseline.target)?;
        validate_candidate_scope(
            &baseline.target,
            &candidate.capability_ids,
            candidate
                .criteria
                .iter()
                .map(|criterion| (criterion.subject_kind, criterion.subject_id.as_str())),
        )?;
    }
    Ok(())
}

fn validate_digest(value: &str) -> Result<()> {
    if value.strip_prefix("sha256:").is_some_and(|hash| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    }) {
        Ok(())
    } else {
        Err(invalid("invalid historical release evidence digest"))
    }
}

fn require_distinct<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<BTreeSet<&'a str>> {
    let mut result = BTreeSet::new();
    for value in values {
        text(value)?;
        if !result.insert(value) || result.len() > MAX_RECORDS_PER_CANDIDATE {
            return Err(invalid(
                "nonunique or oversized historical release evidence collection",
            ));
        }
    }
    Ok(result)
}

impl CandidateEvidence {
    fn validate(&self) -> Result<()> {
        if self.capability_ids.is_empty()
            || self.criteria.is_empty()
            || self.accepted_changes.is_empty()
        {
            return Err(invalid("historical release candidate scope is incomplete"));
        }
        for value in [
            &self.source_project_id,
            &self.candidate_id,
            &self.baseline_id,
            &self.approved_by,
            &self.approved_at,
        ] {
            text(value)?;
        }
        for value in [
            &self.digest,
            &self.baseline_digest,
            &self.artifact_identity_digest,
            &self.source_identity_digest,
            &self.destination_digest,
        ] {
            validate_digest(value)?;
        }
        require_distinct(self.capability_ids.iter().map(String::as_str))?;
        let criteria =
            require_distinct(self.criteria.iter().map(|criterion| criterion.id.as_str()))?;
        for criterion in &self.criteria {
            text(&criterion.subject_id)?;
            validate_digest(&criterion.definition_digest)?;
            validate_historical_window_policy(criterion)?;
        }
        let receipts = require_distinct(
            self.accepted_changes
                .iter()
                .map(|change| change.receipt_id.as_str()),
        )?;
        for change in &self.accepted_changes {
            if let Some(source) = &change.source {
                validate_digest(&source.source_snapshot_digest)?;
                for value in [
                    &source.card_id,
                    &source.status,
                    &source.approved_by,
                    &source.approved_at,
                ] {
                    text(value)?;
                }
            }
        }
        require_distinct(
            self.observations
                .iter()
                .map(|item| item.observation_id.as_str()),
        )?;
        for observation in &self.observations {
            validate_historical_window(self, observation)?;
            text(&observation.observed_by)?;
            text(&observation.observed_at)?;
            validate_digest(&observation.payload_digest)?;
            if observation
                .criterion_id
                .as_deref()
                .is_some_and(|id| !criteria.contains(id))
                || observation
                    .integrated_receipt_ids
                    .iter()
                    .any(|id| !receipts.contains(id.as_str()))
            {
                return Err(invalid(
                    "historical observation refers outside its release candidate",
                ));
            }
        }
        require_distinct(
            self.operations
                .iter()
                .map(|item| item.operation_id.as_str()),
        )?;
        for operation in &self.operations {
            operation.validate()?;
        }
        Ok(())
    }
}

impl OperationEvidence {
    fn validate(&self) -> Result<()> {
        validate_digest(&self.digest)?;
        text(&self.authorized_by)?;
        text(&self.authorized_at)?;
        if self.started_by.is_some() != self.started_at.is_some()
            || self.outcomes.len() > MAX_RECORDS_PER_CANDIDATE
        {
            return Err(invalid("invalid historical delivery operation provenance"));
        }
        for value in self.started_by.iter().chain(self.started_at.iter()) {
            text(value)?;
        }
        for (index, outcome) in self.outcomes.iter().enumerate() {
            if outcome.sequence != (index as u64) + 1 {
                return Err(invalid("invalid historical delivery outcome order"));
            }
            text(&outcome.observed_by)?;
            text(&outcome.observed_at)?;
            validate_digest(&outcome.payload_digest)?;
        }
        Ok(())
    }
}

fn validate_historical_window_policy(criterion: &CriterionEvidence) -> Result<()> {
    match (criterion.phase, criterion.observation_window_seconds) {
        (ProductReleasePhase::Ongoing, Some(1..=31_536_000)) => Ok(()),
        (ProductReleasePhase::Ongoing, _) => Err(invalid(
            "historical ongoing criterion has no bounded window",
        )),
        (_, None) => Ok(()),
        _ => Err(invalid(
            "historical non-ongoing criterion declares a window",
        )),
    }
}
fn validate_historical_window(
    candidate: &CandidateEvidence,
    observation: &ObservationEvidence,
) -> Result<()> {
    let criterion = candidate
        .criteria
        .iter()
        .find(|c| Some(&c.id) == observation.criterion_id.as_ref());
    if observation.kind != ProductReleaseObservationKind::Verification
        || criterion.is_none_or(|c| c.phase != ProductReleasePhase::Ongoing)
    {
        return if observation.observation_window.is_none() {
            Ok(())
        } else {
            Err(invalid("historical window is outside ongoing verification"))
        };
    }
    let window = observation
        .observation_window
        .as_ref()
        .ok_or_else(|| invalid("historical ongoing observation lacks window"))?;
    let operation = candidate
        .operations
        .iter()
        .find(|op| {
            op.operation_id == window.operation_id
                && op.digest == window.operation_digest
                && op.status == ProductReleaseDeliveryStatus::Delivered
        })
        .ok_or_else(|| invalid("historical window operation mismatch"))?;
    if !operation.outcomes.last().is_some_and(|outcome| {
        outcome.sequence == window.delivered_outcome_sequence
            && outcome.outcome == ProductReleaseDeliveryOutcomeKind::Delivered
            && outcome.observed_at == window.started_at
    }) {
        return Err(invalid("historical window delivery sequence mismatch"));
    }
    super::ongoing::validate_elapsed(
        criterion.and_then(|c| c.observation_window_seconds),
        window,
        &observation.observed_at,
    )
}
