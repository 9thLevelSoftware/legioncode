use super::{Result, digest, invalid};
use legion_contracts::{
    ids::ProjectId,
    workflow_board::{
        ProductIntegrationRefAuthority,
        release::{
            ProductReleaseAction, ProductReleaseCandidate, ProductReleaseCommandInput,
            ProductReleaseNativeCheckPhase, ProductReleaseObservationKind,
            ProductReleaseObservationResult, ProductReleasePhase,
        },
    },
};
use rusqlite::Connection;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedIntegrationRef {
    pub authority: ProductIntegrationRefAuthority,
    pub desired_commit: String,
}

pub fn require_current(
    conn: &Connection,
    project: &str,
    candidate_id: &str,
) -> Result<PreparedIntegrationRef> {
    require_snapshot(conn, project, candidate_id)
        .map_err(|error| invalid(format!("Integration ref authority unavailable: {error}")))
}
fn require_snapshot(
    conn: &Connection,
    project: &str,
    candidate_id: &str,
) -> Result<PreparedIntegrationRef> {
    if conn.is_autocommit() {
        let tx = conn.unchecked_transaction()?;
        let result = read_authority(&tx, project, candidate_id)?;
        tx.commit()?;
        Ok(result)
    } else {
        read_authority(conn, project, candidate_id)
    }
}
fn read_authority(
    conn: &Connection,
    project: &str,
    candidate_id: &str,
) -> Result<PreparedIntegrationRef> {
    let snapshot = super::read(conn, project)?;
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Integration ref requires a current release candidate"))?;
    let baseline = super::get_accepted_product_baseline(conn, project, &candidate.baseline_id)?
        .ok_or_else(|| invalid("Integration ref requires the current accepted Product baseline"))?;
    if candidate.candidate_id != candidate_id
        || candidate.content.accepted_change_receipt_ids.is_empty()
        || candidate.content.accepted_change_receipt_ids.len() > 100
        || candidate
            .content
            .accepted_change_receipt_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != candidate.content.accepted_change_receipt_ids.len()
        || candidate.content.criteria.len() > 100
        || !candidate.baseline_current
        || snapshot.current_baseline_id.as_deref() != Some(candidate.baseline_id.as_str())
        || baseline.digest != candidate.baseline_digest
        || candidate.digest
            != digest(&(
                &candidate.baseline_id,
                &candidate.baseline_digest,
                &candidate.content,
            ))?
        || !candidate.pre_delivery_ready
        || !candidate.delivery_constraints_ready
        || candidate.approved_by.trim().is_empty()
        || crate::ownership::parse_iso8601_utc_millis(&candidate.approved_at).is_none()
    {
        return Err(invalid(
            "Integration ref candidate, accepted scope, baseline or pre-delivery evidence is stale or incomplete",
        ));
    }
    let anchor = candidate
        .content
        .source_identity
        .strip_prefix("commit:")
        .filter(|value| super::git_integration::exact_commit(value))
        .ok_or_else(|| invalid("Integration ref requires an exact full candidate commit"))?;
    let integration = integration_evidence(conn, project, snapshot.revision, &candidate)?;
    let checks = native_check_evidence(project, &candidate)?;
    let evidence_digest = digest(
        &json!({"schemaVersion":"legioncode-integration-ref-authority/v1","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"approvedBy":candidate.approved_by,"approvedAt":candidate.approved_at,"baselineId":candidate.baseline_id,"baselineDigest":candidate.baseline_digest,"anchorCommit":anchor,"integration":integration,"nativeChecks":checks}),
    )?;
    Ok(PreparedIntegrationRef {
        authority: ProductIntegrationRefAuthority {
            release_revision: snapshot.revision,
            candidate_id: candidate.candidate_id.clone(),
            candidate_digest: candidate.digest.clone(),
            baseline_id: candidate.baseline_id.clone(),
            baseline_digest: candidate.baseline_digest.clone(),
            evidence_digest,
        },
        desired_commit: anchor.into(),
    })
}
fn integration_evidence(
    conn: &Connection,
    project: &str,
    revision: u64,
    candidate: &ProductReleaseCandidate,
) -> Result<Value> {
    let observation = super::latest_observation(
        candidate,
        ProductReleaseObservationKind::Integration,
        None,
    )
    .filter(|observation| super::real_passed(observation))
    .ok_or_else(|| {
        invalid("Integration ref requires the latest real passing native Git ancestry observation")
    })?;
    let retained = observation
        .git_integration_proof
        .as_ref()
        .ok_or_else(|| invalid("Manual integration observation cannot authorize a Git ref"))?;
    let command = ProductReleaseCommandInput {
        project_id: ProjectId::new(project)
            .map_err(|_| invalid("Invalid integration project identity"))?,
        command_id: "integration-ref-authority-read".into(),
        expected_revision: revision,
        expected_baseline_id: Some(candidate.baseline_id.clone()),
        action: ProductReleaseAction::RecordObservation {
            candidate_id: candidate.candidate_id.clone(),
            candidate_digest: candidate.digest.clone(),
            observation: observation.input.clone(),
        },
    };
    let current = super::git_integration::prepare(conn, &command)?
        .ok_or_else(|| invalid("Integration ref requires exact native Git proof"))?;
    if &current != retained
        || observation.observed_by.trim().is_empty()
        || crate::ownership::parse_iso8601_utc_millis(&observation.observed_at).is_none()
    {
        return Err(invalid(
            "Integration ref native Git proof is stale or malformed",
        ));
    }
    Ok(
        json!({"observationId":observation.observation_id,"observationDigest":digest(observation)?,"nativeProofDigest":digest(&current)?,"anchorCommit":current.anchor_commit,"acceptedChanges":current.accepted_changes}),
    )
}
fn native_check_evidence(project: &str, candidate: &ProductReleaseCandidate) -> Result<Vec<Value>> {
    let mut evidence = Vec::new();
    for criterion in candidate.content.criteria.iter().filter(|criterion| {
        criterion.phase == ProductReleasePhase::PreDelivery && criterion.native_check.is_some()
    }) {
        if !super::criterion_verified(candidate, criterion) {
            return Err(invalid(
                "Integration ref requires current exact native pre-delivery Check observations",
            ));
        }
        let check = criterion
            .native_check
            .as_ref()
            .ok_or_else(|| invalid("Planned native Check unavailable"))?;
        let receipt = candidate
            .native_check_receipts
            .iter()
            .find(|receipt| receipt.criterion_id == criterion.id)
            .ok_or_else(|| invalid("Integration ref native Check receipt unavailable"))?;
        if candidate
            .native_check_receipts
            .iter()
            .filter(|current| current.criterion_id == criterion.id)
            .count()
            != 1
        {
            return Err(invalid("Integration ref native Check receipt is ambiguous"));
        }
        let observation = super::latest_observation(
            candidate,
            ProductReleaseObservationKind::Verification,
            Some(&criterion.id),
        )
        .ok_or_else(|| invalid("Integration ref native Check observation unavailable"))?;
        super::validate_observation(candidate, &observation.input)?;
        if receipt.project_id != project
            || receipt.phase != ProductReleaseNativeCheckPhase::Completed
            || receipt.result != Some(ProductReleaseObservationResult::Passed)
            || receipt.exit_code != Some(i64::from(check.expected_exit_code))
            || receipt.source_digest_after.as_ref() != Some(&receipt.source_digest)
            || receipt.runner_digest_after.as_ref() != Some(&receipt.runner_digest)
            || [
                &receipt.source_digest,
                &receipt.runner_digest,
                &receipt.checkout_digest,
            ]
            .iter()
            .any(|value| !exact_digest(value))
            || receipt.authorized_by.trim().is_empty()
            || crate::ownership::parse_iso8601_utc_millis(&receipt.claimed_at).is_none()
            || receipt
                .completed_at
                .as_deref()
                .and_then(crate::ownership::parse_iso8601_utc_millis)
                .is_none()
            || check.expected_stdout.as_ref().is_some_and(|expected| {
                receipt.stdout_digest.as_deref()
                    != Some(super::compute_prefixed_sha256(expected.as_bytes()).as_str())
            })
        {
            return Err(invalid(
                "Integration ref native Check source, runner, result or provenance is incomplete",
            ));
        }
        evidence.push(json!({"criterionId":criterion.id,"criterionDigest":digest(criterion)?,"checkDigest":receipt.check_digest,"receiptId":receipt.receipt_id,"commandId":receipt.command_id,"receiptDigest":digest(receipt)?,"observationId":observation.observation_id,"observationDigest":digest(observation)?,"sourceIdentity":receipt.source_identity,"sourceDigest":receipt.source_digest,"runnerDigest":receipt.runner_digest,"checkoutDigest":receipt.checkout_digest,"result":receipt.result,"exitCode":receipt.exit_code,"stdoutDigest":receipt.stdout_digest,"completedAt":receipt.completed_at}));
    }
    if evidence.is_empty() {
        return Err(invalid(
            "Integration ref requires at least one planned native pre-delivery Check; manual verification is insufficient",
        ));
    }
    Ok(evidence)
}
fn exact_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|raw| {
        raw.len() == 64
            && raw
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[cfg(test)]
#[path = "integration_ref_authority_tests.rs"]
mod tests;
