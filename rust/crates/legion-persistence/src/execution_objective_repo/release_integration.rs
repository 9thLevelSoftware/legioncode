use super::{Result, WriteTx, authority, get_objective, invalid, save, validate_scope};
use legion_contracts::workflow_board::{
    objective::{ExecutionObjective, ExecutionObjectiveStatus, ObjectiveReleaseIntegration},
    release::{
        ProductReleaseAction, ProductReleaseCommandInput, ProductReleaseObservationBoundary,
        ProductReleaseObservationInput, ProductReleaseObservationKind,
        ProductReleaseObservationResult, ProductReleaseSnapshot,
    },
};
use rusqlite::Connection;

pub struct BindRequest<'a> {
    pub id: &'a str,
    pub revision: u64,
    pub release_revision: u64,
    pub candidate_id: &'a str,
    pub candidate_digest: &'a str,
    pub environment: &'a str,
}
pub fn bind(
    conn: &Connection,
    actor: &str,
    session: &str,
    input: &BindRequest<'_>,
    now: i64,
    validate: impl FnOnce(&Connection, &ExecutionObjective) -> Result<()>,
) -> Result<ExecutionObjective> {
    let BindRequest {
        id,
        revision,
        release_revision,
        candidate_id,
        candidate_digest,
        environment,
    } = *input;
    let snapshot =
        crate::product_release_repo::get_release(conn, &get_objective(conn, id)?.project_id)?;
    let tx = WriteTx::begin(conn)?;
    authority(conn, actor, session, now)?;
    let mut objective = get_objective(conn, id)?;
    if objective.revision != revision
        || objective.environment_id != environment
        || objective.wait_for_change_acceptance != Some(true)
        || objective.accepted_changes.is_empty()
        || !matches!(
            objective.status,
            ExecutionObjectiveStatus::ExecutionComplete
                | ExecutionObjectiveStatus::Blocked
                | ExecutionObjectiveStatus::Paused
        )
    {
        return Err(invalid(
            "Bind one exact candidate only after current opted-in Ship acceptance.",
        ));
    }
    if let Some(prior) = &objective.release_integration
        && replay(conn, prior)?.is_some()
    {
        return Err(invalid(
            "Reconcile the prior integration command before binding again.",
        ));
    }
    objective.actor = actor.into();
    objective.session_id = session.into();
    validate_scope(conn, &objective, environment, now)?;
    if super::ship::accepted_changes(conn, &objective)? != objective.accepted_changes {
        return Err(invalid(
            "Exact accepted receipts changed; settle Ship again.",
        ));
    }
    validate(conn, &objective)?;
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Current release candidate required"))?;
    let mut expected: Vec<_> = objective
        .accepted_changes
        .iter()
        .map(|change| change.receipt_id.clone())
        .collect();
    expected.sort();
    let mut selected = candidate.content.accepted_change_receipt_ids.clone();
    selected.sort();
    if snapshot.revision != release_revision
        || candidate.candidate_id != candidate_id
        || candidate.digest != candidate_digest
        || selected != expected
        || snapshot.current_baseline_id != objective.baseline_id
    {
        return Err(invalid(
            "Candidate, accepted receipts, release revision or baseline changed.",
        ));
    }
    let command = integration_command(&objective, candidate, release_revision, expected)?;
    let git_proof = crate::product_release_repo::git_integration::prepare(conn, &command)?
        .ok_or_else(|| invalid("Exact Git inclusion proof required"))?;
    let request_digest =
        crate::product_release_repo::release_command_fingerprint(&command, actor, session)?;
    objective.release_integration = Some(ObjectiveReleaseIntegration {
        git_proof,
        command,
        actor: actor.into(),
        session_id: session.into(),
        request_digest,
        observation_id: None,
    });
    objective.status = ExecutionObjectiveStatus::Running;
    objective.blocker = None;
    objective.revision += 1;
    save(conn, &objective)?;
    tx.commit()?;
    Ok(objective)
}

pub fn validate(
    conn: &Connection,
    id: &str,
    expected: &ObjectiveReleaseIntegration,
    environment: &str,
    now: i64,
) -> Result<ExecutionObjective> {
    let objective = get_objective(conn, id)?;
    if objective.status != ExecutionObjectiveStatus::Running
        || objective.release_integration.as_ref() != Some(expected)
        || expected.observation_id.is_some()
    {
        return Err(invalid(
            "Integration reservation is paused, changed or settled.",
        ));
    }
    validate_scope(conn, &objective, environment, now)?;
    validate_command_scope(conn, &objective, expected)?;
    if super::ship::accepted_changes(conn, &objective)? != objective.accepted_changes {
        return Err(invalid("Exact accepted change receipts changed."));
    }
    if crate::product_release_repo::release_command_fingerprint(
        &expected.command,
        &expected.actor,
        &expected.session_id,
    )? != expected.request_digest
    {
        return Err(invalid("Integration command fingerprint changed."));
    }
    Ok(objective)
}

fn validate_command_scope(
    conn: &Connection,
    objective: &ExecutionObjective,
    gate: &ObjectiveReleaseIntegration,
) -> Result<()> {
    let ProductReleaseAction::RecordObservation { observation, .. } = &gate.command.action else {
        return Err(invalid(
            "Objective continuation permits read-only Git integration only",
        ));
    };
    let mut selected = observation.integrated_receipt_ids.clone();
    selected.sort();
    let mut accepted: Vec<_> = objective
        .accepted_changes
        .iter()
        .map(|change| change.receipt_id.clone())
        .collect();
    accepted.sort();
    if gate.command.project_id.as_str() != objective.project_id
        || gate.command.expected_baseline_id != objective.baseline_id
        || observation.kind != ProductReleaseObservationKind::Integration
        || observation.result != ProductReleaseObservationResult::Passed
        || observation.boundary != ProductReleaseObservationBoundary::Real
        || observation.git_integration_anchor.as_deref()
            != Some(gate.git_proof.anchor_commit.as_str())
        || observation.source_identity != format!("commit:{}", gate.git_proof.anchor_commit)
        || selected != accepted
        || accepted.is_empty()
    {
        return Err(invalid(
            "Integration command left its exact authorized scope",
        ));
    }
    let mut retained: Vec<_> = gate
        .git_proof
        .accepted_changes
        .iter()
        .map(|change| change.receipt_id.clone())
        .collect();
    retained.sort();
    if retained != accepted {
        return Err(invalid("Bound Git receipt set changed"));
    }
    for change in &gate.git_proof.accepted_changes {
        let actual: (Option<String>,String) = conn.query_row("SELECT commit_sha,product_snapshot_digest FROM workflow_board_delivery_receipts WHERE id=?1", [&change.receipt_id], |row|Ok((row.get(0)?,row.get(1)?)))?;
        if actual.0.as_deref() != Some(change.commit_sha.as_str())
            || actual.1 != change.source_digest
        {
            return Err(invalid("Bound Git accepted source tuple changed"));
        }
    }
    Ok(())
}

pub fn replay(
    conn: &Connection,
    gate: &ObjectiveReleaseIntegration,
) -> Result<Option<ProductReleaseSnapshot>> {
    if crate::product_release_repo::release_command_fingerprint(
        &gate.command,
        &gate.actor,
        &gate.session_id,
    )? != gate.request_digest
    {
        return Err(invalid("Integration command fingerprint changed."));
    }
    crate::product_release_repo::replay_release_command(
        conn,
        &gate.command,
        &gate.actor,
        &gate.session_id,
    )
}

pub fn finish(
    conn: &Connection,
    id: &str,
    gate: &ObjectiveReleaseIntegration,
    environment: &str,
    now: i64,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    let mut objective = validate(conn, id, gate, environment, now)?;
    let snapshot = replay(conn, gate)?
        .ok_or_else(|| invalid("Exact integration command receipt unavailable."))?;
    let ProductReleaseAction::RecordObservation {
        candidate_id,
        candidate_digest,
        observation,
    } = &gate.command.action
    else {
        return Err(invalid("Unexpected integration command"));
    };
    let candidate = snapshot
        .current_candidate
        .filter(|candidate| {
            &candidate.candidate_id == candidate_id && &candidate.digest == candidate_digest
        })
        .ok_or_else(|| invalid("Integration candidate changed"))?;
    let current: String = conn.query_row(
        "SELECT current_candidate_id FROM product_release_state WHERE project_id=?1",
        [&objective.project_id],
        |row| row.get(0),
    )?;
    if &current != candidate_id {
        return Err(invalid("The integration candidate was superseded."));
    }
    let sequence = gate
        .command
        .expected_revision
        .checked_add(1)
        .ok_or_else(|| invalid("Release sequence overflow"))?;
    let raw: String = conn.query_row("SELECT observation_json FROM product_release_observations WHERE project_id=?1 AND candidate_id=?2 AND sequence=?3", rusqlite::params![objective.project_id,candidate_id,sequence], |row|row.get(0))?;
    let observed: legion_contracts::workflow_board::release::ProductReleaseObservation =
        serde_json::from_str(&raw)?;
    if snapshot.revision != sequence
        || &observed.input != observation
        || observed.git_integration_proof.as_ref() != Some(&gate.git_proof)
        || observed.observed_by != gate.actor
        || !candidate.observations.contains(&observed)
    {
        return Err(invalid("Exact command-collected observation unavailable"));
    }
    objective
        .release_integration
        .as_mut()
        .ok_or_else(|| invalid("Integration reservation unavailable"))?
        .observation_id = Some(observed.observation_id.clone());
    objective.status = ExecutionObjectiveStatus::ExecutionComplete;
    objective.revision += 1;
    save(conn, &objective)?;
    tx.commit()?;
    Ok(())
}

fn integration_command(
    objective: &ExecutionObjective,
    candidate: legion_contracts::workflow_board::release::ProductReleaseCandidate,
    revision: u64,
    receipts: Vec<String>,
) -> Result<ProductReleaseCommandInput> {
    let anchor = candidate
        .content
        .source_identity
        .strip_prefix("commit:")
        .filter(|commit| crate::product_release_repo::git_integration::exact_commit(commit))
        .ok_or_else(|| invalid("Candidate requires an exact commit source."))?
        .to_owned();
    Ok(ProductReleaseCommandInput {
        project_id: legion_contracts::ids::ProjectId::new(&objective.project_id).map_err(super::repo)?,
        command_id: format!("objective-integration-{}", uuid::Uuid::new_v4()),
        expected_revision: revision,
        expected_baseline_id: objective.baseline_id.clone(),
        action: ProductReleaseAction::RecordObservation {
            candidate_id: candidate.candidate_id,
            candidate_digest: candidate.digest,
            observation: ProductReleaseObservationInput {
                native_check_receipt_id: None,
                git_integration_anchor: Some(anchor),
                observation_window: None,
                integrated_receipt_ids: receipts,
                kind: ProductReleaseObservationKind::Integration,
                criterion_id: None,
                artifact_identity: candidate.content.artifact_identity,
                source_identity: candidate.content.source_identity,
                destination: candidate.content.destination,
                result: ProductReleaseObservationResult::Passed,
                boundary: ProductReleaseObservationBoundary::Real,
                observation_summary: "Built-in read-only Git inclusion of the exact accepted commits.".into(),
                procedure: "Bounded native Git commit ancestry inspection.".into(),
                limitations: "Proves commit inclusion only; does not establish integrated test results or publish a release.".into(),
            },
        },
    })
}
