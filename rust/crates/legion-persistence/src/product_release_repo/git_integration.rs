use super::{Result, invalid, read, receipt_current};
use legion_contracts::workflow_board::release::{
    ProductReleaseAction, ProductReleaseCommandInput, ProductReleaseGitAcceptedChange,
    ProductReleaseGitIntegrationProof, ProductReleaseObservationBoundary,
    ProductReleaseObservationKind, ProductReleaseObservationResult,
};
use rusqlite::{Connection, OptionalExtension as _, params};
pub fn exact_commit(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
pub fn prepare(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
) -> Result<Option<ProductReleaseGitIntegrationProof>> {
    let ProductReleaseAction::RecordObservation {
        candidate_id,
        candidate_digest,
        observation,
    } = &input.action
    else {
        return Ok(None);
    };
    let Some(anchor) = &observation.git_integration_anchor else {
        return Ok(None);
    };
    if !exact_commit(anchor)
        || observation.kind != ProductReleaseObservationKind::Integration
        || observation.result != ProductReleaseObservationResult::Passed
        || observation.boundary != ProductReleaseObservationBoundary::Real
    {
        return Err(invalid(
            "Git integration requires an exact full commit anchor and real passing integration observation",
        ));
    }
    let snapshot = read(conn, input.project_id.as_str())?;
    if snapshot.revision != input.expected_revision
        || snapshot.current_baseline_id != input.expected_baseline_id
    {
        return Err(invalid(
            "Git integration release revision or baseline changed",
        ));
    }
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Git integration requires the current approved candidate"))?;
    if candidate.candidate_id != *candidate_id
        || candidate.digest != *candidate_digest
        || !candidate.baseline_current
        || candidate.content.source_identity != format!("commit:{anchor}")
        || observation.source_identity != candidate.content.source_identity
    {
        return Err(invalid(
            "Git integration anchor must exactly equal the approved candidate commit source identity",
        ));
    }
    super::validate_observation(&candidate, observation)?;
    let mut requested = observation.integrated_receipt_ids.clone();
    requested.sort();
    let mut selected = candidate.content.accepted_change_receipt_ids.clone();
    selected.sort();
    if requested != selected || selected.is_empty() || selected.len() > 100 {
        return Err(invalid(
            "Git integration requires the exact selected accepted receipt set, bounded to 100",
        ));
    }
    let mut accepted_changes = Vec::new();
    for receipt in selected {
        if !receipt_current(conn, input.project_id.as_str(), &receipt)? {
            return Err(invalid("Git integration accepted receipt is stale"));
        }
        let (commit, source_digest): (Option<String>, String) = conn.query_row(
            "SELECT commit_sha,product_snapshot_digest FROM workflow_board_delivery_receipts WHERE id=?1",
            params![receipt],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let commit = commit
            .filter(|commit| exact_commit(commit))
            .ok_or_else(|| {
                invalid("Git integration requires every selected receipt's exact retained commit")
            })?;
        if source_digest.trim().is_empty() {
            return Err(invalid(
                "Git integration requires a retained accepted source digest",
            ));
        }
        // Acceptance can precede commit; a dirty snapshot does not identify its base HEAD as the accepted change.
        let clean_source = super::compute_prefixed_sha256(format!("HEAD\0{commit}\0").as_bytes());
        if source_digest != clean_source {
            return Err(invalid(
                "Git integration cannot equate an accepted dirty or unverifiable source snapshot with its base HEAD commit",
            ));
        }
        let proof:Option<String>=conn.query_row("SELECT source_digest FROM workflow_board_delivery_commit_proofs WHERE receipt_id=?1 AND proof_version=1 AND boundary='raw-git-tree-endpoints-v1' AND commit_sha=?2 AND snapshot_digest=?3",params![receipt,commit,source_digest],|row|row.get(0)).optional()?;
        let accepted_source_digest=proof.filter(|value|value.strip_prefix("sha256:").is_some_and(|hex|hex.len()==64 && hex.bytes().all(|byte|byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))).ok_or_else(||invalid("Git integration requires a versioned native exact-commit acceptance proof; legacy or dirty acceptance is not retroactively upgraded"))?;
        accepted_changes.push(ProductReleaseGitAcceptedChange {
            verification_version: Some(1),
            accepted_source_digest: Some(accepted_source_digest),
            receipt_id: receipt,
            commit_sha: commit,
            source_digest,
        });
    }
    Ok(Some(ProductReleaseGitIntegrationProof {
        anchor_commit: anchor.clone(),
        accepted_changes,
    }))
}
pub(super) fn validate_collected(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    proof: Option<&ProductReleaseGitIntegrationProof>,
) -> Result<()> {
    let expected = prepare(conn, input)?;
    if expected.as_ref() != proof {
        return Err(invalid(
            "Git integration requires current native-collected proof; receipt or source identity changed",
        ));
    }
    Ok(())
}
