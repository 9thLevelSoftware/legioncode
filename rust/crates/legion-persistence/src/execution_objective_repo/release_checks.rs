use super::{Result, WriteTx, authority, get_objective, invalid, save, validate_scope};
use crate::product_release_repo::{self as release, native_check};
use legion_contracts::workflow_board::{
    objective::{
        ExecutionObjective, ExecutionObjectiveStatus, ObjectiveReleaseCheckTarget,
        ObjectiveReleaseChecks,
    },
    objective_rpc::{ExecutionObjectiveAction, ExecutionObjectiveCommandInput},
    release::{
        ProductReleaseAction, ProductReleaseCandidate, ProductReleaseCommandInput,
        ProductReleaseNativeCheckPhase, ProductReleaseObservationBoundary,
        ProductReleaseObservationInput, ProductReleaseObservationKind,
        ProductReleaseObservationResult, RunReleaseNativeCheckInput,
    },
};
use rusqlite::Connection;

fn fingerprint(gate: &ObjectiveReleaseChecks) -> Result<String> {
    let mut frozen = gate.clone();
    frozen.fingerprint.clear();
    frozen.cursor = 0;
    for target in &mut frozen.targets {
        target.receipt_id = None;
        target.observation_id = None;
    }
    Ok(
        crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(
            &serde_json::to_vec(&frozen)?,
        ),
    )
}
pub fn bind(
    conn: &Connection,
    actor: &str,
    session: &str,
    input: &ExecutionObjectiveCommandInput,
    environment: &str,
    now: i64,
    verify: impl FnOnce(&Connection, &ExecutionObjective) -> Result<()>,
) -> Result<ExecutionObjective> {
    let ExecutionObjectiveAction::BindReleaseChecks {
        objective_id,
        expected_revision,
        expected_release_revision,
        candidate_id,
        candidate_digest,
        criterion_ids,
    } = &input.action
    else {
        return Err(invalid("Exact Check binding action required"));
    };
    let tx = WriteTx::begin(conn)?;
    authority(conn, actor, session, now)?;
    let mut objective = get_objective(conn, objective_id)?;
    if objective.project_id != input.project_id.as_str()
        || objective.environment_id != environment
        || objective.revision != *expected_revision
        || !matches!(
            objective.status,
            ExecutionObjectiveStatus::ExecutionComplete
                | ExecutionObjectiveStatus::Blocked
                | ExecutionObjectiveStatus::Paused
        )
        || criterion_ids.is_empty()
        || criterion_ids.len() > 8
        || criterion_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != criterion_ids.len()
    {
        return Err(invalid(
            "Bind 1-8 unique exact Checks only after completed Git inclusion",
        ));
    }
    require_rebind_safe(conn, &objective, now)?;
    objective.actor = actor.into();
    objective.session_id = session.into();
    validate_scope(conn, &objective, environment, now)?;
    verify(conn, &objective)?;
    let snapshot = release::read(conn, &objective.project_id)?;
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Current candidate required"))?;
    if snapshot.revision != *expected_release_revision
        || snapshot.current_baseline_id != objective.baseline_id
        || &candidate.candidate_id != candidate_id
        || &candidate.digest != candidate_digest
    {
        return Err(invalid(
            "Exact release candidate, baseline and revision required",
        ));
    }
    let integration_id = integration_current(&objective, &candidate)?;
    let targets = criterion_ids
        .iter()
        .enumerate()
        .map(|(ordinal, id)| {
            target(
                &objective,
                &candidate,
                id,
                *expected_release_revision,
                ordinal,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut gate = ObjectiveReleaseChecks {
        candidate_id: candidate_id.clone(),
        candidate_digest: candidate_digest.clone(),
        source_identity: candidate.content.source_identity.clone(),
        integration_observation_id: integration_id,
        actor: actor.into(),
        session_id: session.into(),
        fingerprint: String::new(),
        cursor: 0,
        targets,
    };
    for target in &gate.targets {
        if target.input.expected_revision == snapshot.revision {
            native_check::prepare(conn, &target.input)?;
        } else {
            let mut first = target.input.clone();
            first.expected_revision = snapshot.revision;
            native_check::prepare(conn, &first)?;
        }
    }
    gate.fingerprint = fingerprint(&gate)?;
    objective.release_checks = Some(gate);
    objective.status = ExecutionObjectiveStatus::Running;
    objective.blocker = None;
    objective.revision += 1;
    save(conn, &objective)?;
    tx.commit()?;
    Ok(objective)
}

fn require_rebind_safe(conn: &Connection, objective: &ExecutionObjective, now: i64) -> Result<()> {
    if let Some(prior) = &objective.release_checks {
        if objective.status == ExecutionObjectiveStatus::ExecutionComplete {
            return Err(invalid(
                "This objective's release Check scope is already complete",
            ));
        }
        let target = prior
            .targets
            .get(prior.cursor)
            .ok_or_else(|| invalid("Prior Check cursor unavailable"))?;
        if let Some(receipt) =
            native_check::replay(conn, &target.input, &prior.actor, &prior.session_id)?
        {
            if receipt.phase == ProductReleaseNativeCheckPhase::Claimed {
                return Err(invalid(
                    "Unobserved Check process remains fenced; reauthorization cannot clear it",
                ));
            }
            if receipt.phase == ProductReleaseNativeCheckPhase::Completed
                && receipt.result == Some(ProductReleaseObservationResult::Passed)
            {
                if !observation_committed(conn, prior)?
                    && authority(conn, &prior.actor, &prior.session_id, now).is_err()
                {
                    return Ok(());
                }
                return Err(invalid(
                    "Resume the exact completed Check reservation instead of rerunning it",
                ));
            }
        }
    } else if objective.status != ExecutionObjectiveStatus::ExecutionComplete {
        return Err(invalid(
            "Current completed Git inclusion is required before binding Checks",
        ));
    }
    Ok(())
}

pub fn can_reauthorize(
    conn: &Connection,
    objective: &ExecutionObjective,
    now: i64,
) -> Result<bool> {
    let Some(gate) = &objective.release_checks else {
        return Ok(false);
    };
    if !matches!(
        objective.status,
        ExecutionObjectiveStatus::Blocked | ExecutionObjectiveStatus::Paused
    ) || fingerprint(gate)? != gate.fingerprint
        || require_rebind_safe(conn, objective, now).is_err()
        || super::ship::accepted_changes(conn, objective)? != objective.accepted_changes
    {
        return Ok(false);
    }
    let snapshot = release::read(conn, &objective.project_id)?;
    let Some(candidate) = snapshot.current_candidate else {
        return Ok(false);
    };
    Ok(snapshot.current_baseline_id == objective.baseline_id
        && candidate.candidate_id == gate.candidate_id
        && candidate.digest == gate.candidate_digest
        && candidate.content.source_identity == gate.source_identity
        && integration_current(objective, &candidate)
            .is_ok_and(|id| id == gate.integration_observation_id))
}

fn integration_current(
    objective: &ExecutionObjective,
    candidate: &ProductReleaseCandidate,
) -> Result<String> {
    let integration = objective
        .release_integration
        .as_ref()
        .ok_or_else(|| invalid("Objective Git inclusion required"))?;
    let id = integration
        .observation_id
        .as_ref()
        .ok_or_else(|| invalid("Recorded Git inclusion required"))?;
    let ProductReleaseAction::RecordObservation {
        candidate_id,
        candidate_digest,
        observation,
    } = &integration.command.action
    else {
        return Err(invalid("Unexpected integration reservation"));
    };
    if &candidate.candidate_id != candidate_id
        || &candidate.digest != candidate_digest
        || !candidate.baseline_current
        || !candidate.observations.iter().any(|row| {
            &row.observation_id == id
                && &row.input == observation
                && row.git_integration_proof.as_ref() == Some(&integration.git_proof)
        })
        || candidate
            .observations
            .iter()
            .rev()
            .find(|row| row.input.kind == ProductReleaseObservationKind::Integration)
            .is_none_or(|row| &row.observation_id != id)
    {
        return Err(invalid(
            "Exact objective Git inclusion is no longer current",
        ));
    }
    let mut accepted: Vec<_> = objective
        .accepted_changes
        .iter()
        .map(|change| change.receipt_id.clone())
        .collect();
    accepted.sort();
    let mut selected = candidate.content.accepted_change_receipt_ids.clone();
    selected.sort();
    if selected != accepted {
        return Err(invalid("Accepted change scope changed"));
    }
    Ok(id.clone())
}

fn target(
    objective: &ExecutionObjective,
    candidate: &ProductReleaseCandidate,
    criterion: &str,
    revision: u64,
    ordinal: usize,
) -> Result<ObjectiveReleaseCheckTarget> {
    let criterion = candidate
        .content
        .criteria
        .iter()
        .find(|row| row.id == criterion)
        .ok_or_else(|| invalid("Exact criterion required"))?;
    native_check::validate_criterion(criterion, &candidate.content.source_identity)?;
    if criterion.native_check.is_none() {
        return Err(invalid("Only approved native Check criteria can continue"));
    }
    let revision = revision
        .checked_add(u64::try_from(ordinal).map_err(super::repo)?)
        .ok_or_else(|| invalid("Release revision overflow"))?;
    let nonce = uuid::Uuid::new_v4();
    Ok(ObjectiveReleaseCheckTarget {
        input:RunReleaseNativeCheckInput{project_id:legion_contracts::ids::ProjectId::new(&objective.project_id).map_err(super::repo)?,command_id:format!("objective-release-check-{nonce}"),expected_revision:revision,expected_baseline_id:objective.baseline_id.clone(),candidate_id:candidate.candidate_id.clone(),candidate_digest:candidate.digest.clone(),criterion_id:criterion.id.clone()},
        observation:ProductReleaseCommandInput {project_id:legion_contracts::ids::ProjectId::new(&objective.project_id).map_err(super::repo)?,command_id:format!("objective-release-observation-{nonce}"),expected_revision:revision,expected_baseline_id:objective.baseline_id.clone(),action:ProductReleaseAction::RecordObservation {candidate_id:candidate.candidate_id.clone(),candidate_digest:candidate.digest.clone(),observation:ProductReleaseObservationInput {
            native_check_receipt_id:None,git_integration_anchor:None,observation_window:None,integrated_receipt_ids:vec![],kind:ProductReleaseObservationKind::Verification,criterion_id:Some(criterion.id.clone()),artifact_identity:candidate.content.artifact_identity.clone(),source_identity:candidate.content.source_identity.clone(),destination:candidate.content.destination.clone(),result:ProductReleaseObservationResult::Passed,boundary:ProductReleaseObservationBoundary::Real,procedure:criterion.procedure.clone(),observation_summary:"Exact approved native Check receipt passed its declared predicate.".into(),limitations:"Mutable checkout and direct runner endpoint evidence; no immutable whole-toolchain or external delivery claim.".into(),
        }}},receipt_id:None,observation_id:None,
    })
}

pub fn validate(
    conn: &Connection,
    id: &str,
    gate: &ObjectiveReleaseChecks,
    environment: &str,
    now: i64,
) -> Result<ExecutionObjective> {
    let objective = get_objective(conn, id)?;
    if objective.status != ExecutionObjectiveStatus::Running
        || objective.release_checks.as_ref() != Some(gate)
        || gate.targets.is_empty()
        || gate.targets.len() > 8
        || gate.cursor >= gate.targets.len()
        || fingerprint(gate)? != gate.fingerprint
    {
        return Err(invalid(
            "Release Check reservation paused, changed or settled",
        ));
    }
    if !observation_committed(conn, gate)? {
        authority(conn, &gate.actor, &gate.session_id, now)?;
    }
    validate_scope(conn, &objective, environment, now)?;
    if super::ship::accepted_changes(conn, &objective)? != objective.accepted_changes {
        return Err(invalid("Accepted changes changed"));
    }
    let snapshot = release::read(conn, &objective.project_id)?;
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Current candidate required"))?;
    if candidate.candidate_id != gate.candidate_id
        || candidate.digest != gate.candidate_digest
        || candidate.content.source_identity != gate.source_identity
        || snapshot.current_baseline_id != objective.baseline_id
        || integration_current(&objective, &candidate)? != gate.integration_observation_id
    {
        return Err(invalid("Bound release scope changed"));
    }
    for target in gate.targets.iter().take(gate.cursor) {
        validate_recorded(conn, gate, target)?;
    }
    Ok(objective)
}

pub fn observation(
    conn: &Connection,
    gate: &ObjectiveReleaseChecks,
) -> Result<ProductReleaseCommandInput> {
    let target = gate
        .targets
        .get(gate.cursor)
        .ok_or_else(|| invalid("Check cursor unavailable"))?;
    let receipt = native_check::replay(conn, &target.input, &gate.actor, &gate.session_id)?
        .ok_or_else(|| invalid("Exact trusted Check receipt unavailable"))?;
    if receipt.phase != ProductReleaseNativeCheckPhase::Completed
        || receipt.result != Some(ProductReleaseObservationResult::Passed)
    {
        return Err(invalid(
            "Native Check unavailable, failed or interrupted; explicit human intervention required",
        ));
    }
    let mut command = target.observation.clone();
    let ProductReleaseAction::RecordObservation { observation, .. } = &mut command.action else {
        return Err(invalid("Unexpected observation"));
    };
    observation.native_check_receipt_id = Some(receipt.receipt_id);
    Ok(command)
}

pub fn observation_committed(conn: &Connection, gate: &ObjectiveReleaseChecks) -> Result<bool> {
    let Some(target) = gate.targets.get(gate.cursor) else {
        return Err(invalid("Check cursor unavailable"));
    };
    let Some(receipt) = native_check::replay(conn, &target.input, &gate.actor, &gate.session_id)?
    else {
        return Ok(false);
    };
    if receipt.phase != ProductReleaseNativeCheckPhase::Completed
        || receipt.result != Some(ProductReleaseObservationResult::Passed)
    {
        return Ok(false);
    }
    let command = observation(conn, gate)?;
    Ok(release::replay_release_command(conn, &command, &gate.actor, &gate.session_id)?.is_some())
}

fn validate_recorded(
    conn: &Connection,
    gate: &ObjectiveReleaseChecks,
    target: &ObjectiveReleaseCheckTarget,
) -> Result<()> {
    let receipt = native_check::replay(conn, &target.input, &gate.actor, &gate.session_id)?
        .ok_or_else(|| invalid("Recorded Check receipt unavailable"))?;
    if target.receipt_id.as_deref() != Some(receipt.receipt_id.as_str())
        || receipt.phase != ProductReleaseNativeCheckPhase::Completed
        || receipt.result != Some(ProductReleaseObservationResult::Passed)
    {
        return Err(invalid("Recorded Check receipt changed"));
    }
    let raw:String=conn.query_row("SELECT observation_json FROM product_release_observations WHERE project_id=?1 AND candidate_id=?2 AND sequence=?3",rusqlite::params![target.input.project_id.as_str(),target.input.candidate_id,target.observation.expected_revision+1],|row|row.get(0))?;
    let row: legion_contracts::workflow_board::release::ProductReleaseObservation =
        serde_json::from_str(&raw)?;
    let mut expected = target.observation.clone();
    let ProductReleaseAction::RecordObservation { observation, .. } = &mut expected.action else {
        return Err(invalid("Unexpected observation"));
    };
    observation.native_check_receipt_id = Some(receipt.receipt_id);
    if target.observation_id.as_deref() != Some(row.observation_id.as_str())
        || row.input != *observation
        || row.observed_by != gate.actor
    {
        return Err(invalid("Exact recorded Check observation changed"));
    }
    let candidate = release::read(conn, target.input.project_id.as_str())?
        .current_candidate
        .ok_or_else(|| invalid("Candidate unavailable"))?;
    if candidate
        .observations
        .iter()
        .rev()
        .find(|observed| {
            observed.input.kind == ProductReleaseObservationKind::Verification
                && observed.input.criterion_id.as_deref()
                    == Some(target.input.criterion_id.as_str())
        })
        .is_none_or(|latest| latest.observation_id != row.observation_id)
    {
        return Err(invalid(
            "Exact objective Check observation is no longer latest for its criterion",
        ));
    }
    native_check::validate_observation(
        conn,
        target.input.project_id.as_str(),
        &candidate,
        &row.input,
    )?;
    Ok(())
}

pub fn finish(
    conn: &Connection,
    id: &str,
    gate: &ObjectiveReleaseChecks,
    environment: &str,
    now: i64,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    let mut objective = validate(conn, id, gate, environment, now)?;
    let target = &gate.targets[gate.cursor];
    let command = observation(conn, gate)?;
    if release::replay_release_command(conn, &command, &gate.actor, &gate.session_id)?.is_none() {
        return Err(invalid("Exact observation command receipt required"));
    }
    let raw:String=conn.query_row("SELECT observation_json FROM product_release_observations WHERE project_id=?1 AND candidate_id=?2 AND sequence=?3",rusqlite::params![target.input.project_id.as_str(),target.input.candidate_id,target.observation.expected_revision+1],|row|row.get(0))?;
    let observed: legion_contracts::workflow_board::release::ProductReleaseObservation =
        serde_json::from_str(&raw)?;
    let next = objective
        .release_checks
        .as_mut()
        .ok_or_else(|| invalid("Reservation missing"))?;
    next.targets[gate.cursor]
        .receipt_id
        .clone_from(&observed.input.native_check_receipt_id);
    next.targets[gate.cursor].observation_id = Some(observed.observation_id);
    validate_recorded(conn, next, &next.targets[gate.cursor])?;
    next.cursor += 1;
    if next.cursor == next.targets.len() {
        objective.status = ExecutionObjectiveStatus::ExecutionComplete;
    }
    objective.revision += 1;
    save(conn, &objective)?;
    tx.commit()?;
    Ok(())
}
