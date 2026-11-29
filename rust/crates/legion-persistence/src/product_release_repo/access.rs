use legion_contracts::workflow_board::release::{
    ProductReleaseAccessDependency, ProductReleaseAccessSetup,
    ProductReleaseAccessStatus as Status, ProductReleaseCandidate, ProductReleaseCriterion,
    ProductReleaseObservationBoundary, ProductReleaseObservationInput,
    ProductReleaseObservationKind as Kind, ProductReleaseObservationResult as Outcome,
};

use super::{Result, invalid, latest_observation, real_passed};

pub(super) fn validate_setup(setup: &ProductReleaseAccessSetup) -> Result<()> {
    for text in [
        &setup.capability,
        &setup.environment,
        &setup.owner,
        &setup.setup_action,
        &setup.validation_procedure,
        &setup.expected_observation,
    ] {
        if text.trim().is_empty() || text.len() > 8_192 {
            return Err(invalid(
                "access setup fields must be nonempty and at most 8192 bytes",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_observation(
    candidate: &ProductReleaseCandidate,
    observation: &ProductReleaseObservationInput,
) -> Result<()> {
    let setup = candidate
        .content
        .criteria
        .iter()
        .find(|criterion| Some(&criterion.id) == observation.criterion_id.as_ref())
        .and_then(|criterion| criterion.access_setup.as_ref())
        .ok_or_else(|| invalid("access validation requires an approved setup handoff"))?;
    if observation.procedure != setup.validation_procedure {
        return Err(invalid(
            "access validation differs from the approved setup procedure",
        ));
    }
    Ok(())
}

pub(super) fn dependency(
    candidate: &ProductReleaseCandidate,
    criterion: &ProductReleaseCriterion,
) -> Option<ProductReleaseAccessDependency> {
    criterion.access_setup.as_ref()?;
    let observation = latest_observation(candidate, Kind::AccessValidation, Some(&criterion.id));
    let status = match observation {
        None => Status::Pending,
        Some(o) if o.input.boundary == ProductReleaseObservationBoundary::Simulated => {
            Status::Simulated
        }
        Some(o) => match o.input.result {
            Outcome::Passed => Status::Validated,
            Outcome::Failed => Status::Failed,
            Outcome::Pending | Outcome::Error | Outcome::Inconclusive => Status::Pending,
        },
    };
    Some(ProductReleaseAccessDependency {
        criterion_id: criterion.id.clone(),
        status,
        observation_id: observation.map(|observation| observation.observation_id.clone()),
    })
}

pub(super) fn validated(
    candidate: &ProductReleaseCandidate,
    criterion: &ProductReleaseCriterion,
) -> bool {
    latest_observation(candidate, Kind::AccessValidation, Some(&criterion.id))
        .is_some_and(real_passed)
}

pub(super) fn verification_current(
    candidate: &ProductReleaseCandidate,
    criterion: &ProductReleaseCriterion,
) -> bool {
    if criterion.access_setup.is_none() {
        return true;
    }
    // A later loss or revalidation of access invalidates earlier dependent evidence.
    candidate
        .observations
        .iter()
        .rev()
        .find(|observation| {
            observation.input.criterion_id.as_deref() == Some(criterion.id.as_str())
                && matches!(
                    observation.input.kind,
                    Kind::Verification | Kind::AccessValidation
                )
        })
        .is_some_and(|observation| observation.input.kind == Kind::Verification)
        && validated(candidate, criterion)
}
