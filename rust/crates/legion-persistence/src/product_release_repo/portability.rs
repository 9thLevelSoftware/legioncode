//! Replayable release manifests, quarantined from all live release state.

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

fn read_change(
    conn: &Connection,
    project: &str,
    receipt_id: String,
) -> Result<AcceptedChangeEvidence> {
    let row: Option<(String, String, String, String, String)> = conn.query_row(
        "SELECT r.card_id, r.product_snapshot_digest, r.status, r.approved_by, r.approved_at
         FROM workflow_board_delivery_receipts r JOIN workflow_board_cards c ON c.card_id = r.card_id
         WHERE c.project_id = ?1 AND r.id = ?2",
        params![project, receipt_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    ).optional()?;
    let source = row
        .map(
            |(card_id, snapshot, status, approved_by, approved_at)| -> Result<_> {
                Ok(ChangeReceiptEvidence {
                    card_id,
                    source_snapshot_digest: digest(&snapshot)?,
                    status,
                    approved_by,
                    approved_at,
                })
            },
        )
        .transpose()?;
    Ok(AcceptedChangeEvidence { receipt_id, source })
}

fn read_observations(
    conn: &Connection,
    project: &str,
    candidate: &str,
) -> Result<Vec<ObservationEvidence>> {
    let observations: Vec<ProductReleaseObservation> = read_json_records(
        conn,
        "SELECT observation_json FROM product_release_observations
         WHERE project_id = ?1 AND candidate_id = ?2 ORDER BY sequence LIMIT ?3",
        params![project, candidate, MAX_RECORDS_PER_CANDIDATE + 1],
    )?;
    observations
        .into_iter()
        .map(|record| {
            Ok(ObservationEvidence {
                payload_digest: digest(&record.input)?,
                observation_window: record.input.observation_window,
                observation_id: record.observation_id,
                kind: record.input.kind,
                criterion_id: record.input.criterion_id,
                integrated_receipt_ids: record.input.integrated_receipt_ids,
                result: record.input.result,
                boundary: record.input.boundary,
                observed_by: record.observed_by,
                observed_at: record.observed_at,
            })
        })
        .collect()
}

fn read_exceptions(
    conn: &Connection,
    project: &str,
    candidate: &str,
) -> Result<Vec<ExceptionEvidence>> {
    super::exceptions::list(conn, project, candidate)?
        .into_iter()
        .map(|record| {
            Ok(ExceptionEvidence {
                payload_digest: digest(&record)?,
                operation_digest: digest(&record.operation)?,
                exception_id: record.exception_id,
                digest: record.digest,
                requirement_id: record.requirement_id,
                criterion_id: record.criterion_id,
                authorized_by: record.authorized_by,
                authorized_session: record.authorized_session,
                authorized_at: record.authorized_at,
                revoked_by: record.revoked_by,
                revoked_session: record.revoked_session,
                revoked_at: record.revoked_at,
            })
        })
        .collect()
}

fn validate_exception_evidence(
    candidate: &CandidateEvidence,
    target: &legion_contracts::workflow_board::product::ProductTargetContent,
) -> Result<()> {
    let ids = require_distinct(
        candidate
            .release_exceptions
            .iter()
            .map(|record| record.exception_id.as_str()),
    )?;
    if ids.len() > 100 {
        return Err(invalid("historical release exception count exceeds bound"));
    }
    for record in &candidate.release_exceptions {
        for value in [
            &record.digest,
            &record.operation_digest,
            &record.payload_digest,
        ] {
            validate_digest(value)?;
        }
        for value in [
            &record.authorized_by,
            &record.authorized_session,
            &record.authorized_at,
        ]
        .into_iter()
        .chain(record.revoked_by.iter())
        .chain(record.revoked_session.iter())
        .chain(record.revoked_at.iter())
        {
            text(value)?;
        }
        if record.revoked_at.is_some() != record.revoked_by.is_some()
            || record.revoked_at.is_some() != record.revoked_session.is_some()
        {
            return Err(invalid(
                "historical exception revocation attribution is incomplete",
            ));
        }
        if !target.requirements.iter().any(|requirement| {
            requirement.id == record.requirement_id
                && requirement.allow_release_exception == Some(true)
        }) || !candidate.criteria.iter().any(|criterion| {
            criterion.id == record.criterion_id
                && criterion.subject_id == record.requirement_id
                && criterion.subject_kind == ProductReleaseSubjectKind::Requirement
                && criterion.phase == ProductReleasePhase::PreDelivery
        }) {
            return Err(invalid(
                "historical exception has no explicitly allowed exact requirement criterion",
            ));
        }
    }
    for operation in &candidate.operations {
        require_distinct(operation.exception_ids.iter().map(String::as_str))?;
        for id in &operation.exception_ids {
            if !candidate.release_exceptions.iter().any(|record| {
                record.exception_id == *id
                    && operation.operation_digest.as_deref()
                        == Some(record.operation_digest.as_str())
            }) {
                return Err(invalid(
                    "historical operation refers to an unknown or different release exception",
                ));
            }
        }
        if let Some(value) = &operation.operation_digest {
            validate_digest(value)?;
        }
    }
    Ok(())
}

fn read_operations(
    conn: &Connection,
    project: &str,
    candidate: &str,
    candidate_digest: &str,
) -> Result<Vec<OperationEvidence>> {
    let operations: Vec<ProductReleaseDeliveryOperation> = read_json_records(
        conn,
        "SELECT operation_json FROM product_release_delivery_operations
         WHERE project_id = ?1 AND json_extract(operation_json, '$.candidateId') = ?2
         ORDER BY sequence LIMIT ?3",
        params![project, candidate, MAX_RECORDS_PER_CANDIDATE + 1],
    )?;
    operations
        .into_iter()
        .map(|operation| {
            if operation.candidate_digest != candidate_digest {
                return Err(invalid(
                    "release operation is bound to a different candidate digest",
                ));
            }
            let outcomes = operation
                .outcomes
                .into_iter()
                .map(|outcome| {
                    Ok(OutcomeEvidence {
                        payload_digest: digest(&outcome)?,
                        sequence: outcome.sequence,
                        outcome: outcome.outcome,
                        observed_by: outcome.observed_by,
                        observed_at: outcome.observed_at,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(OperationEvidence {
                operation_digest: if operation.exception_ids.is_empty() {
                    None
                } else {
                    Some(digest(&operation.operation)?)
                },
                exception_ids: operation.exception_ids,
                operation_id: operation.operation_id,
                digest: operation.digest,
                status: operation.status,
                authorized_by: operation.authorized_by,
                authorized_at: operation.authorized_at,
                started_by: operation.started_by,
                started_at: operation.started_at,
                outcomes,
            })
        })
        .collect()
}

fn read_json_records<T: DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    args: impl Params,
) -> Result<Vec<T>> {
    let mut statement = conn.prepare_cached(sql)?;
    let mut rows = statement.query(args)?;
    let mut result = Vec::new();
    let mut bytes = 0usize;
    while let Some(row) = rows.next()? {
        let json: String = row.get(0)?;
        bytes = bytes.saturating_add(json.len());
        if result.len() >= MAX_RECORDS_PER_CANDIDATE || bytes > MAX_ARCHIVE_BYTES {
            return Err(invalid(
                "release evidence records exceed the portable bound",
            ));
        }
        result.push(serde_json::from_str(&json)?);
    }
    Ok(result)
}

fn read_archive(conn: &Connection, project: &str) -> Result<Option<PortableReleaseEvidence>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT manifest_json FROM product_release_evidence_archives WHERE project_id = ?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    json.as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(Into::into)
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
