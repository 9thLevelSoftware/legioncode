use super::*;

pub(super) fn read_change(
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

pub(super) fn read_observations(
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

pub(super) fn read_exceptions(
    conn: &Connection,
    project: &str,
    candidate: &str,
) -> Result<Vec<ExceptionEvidence>> {
    super::super::exceptions::list(conn, project, candidate)?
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

pub(super) fn validate_exception_evidence(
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

pub(super) fn read_operations(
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

pub(super) fn read_json_records<T: DeserializeOwned>(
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

pub(super) fn read_archive(
    conn: &Connection,
    project: &str,
) -> Result<Option<PortableReleaseEvidence>> {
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
