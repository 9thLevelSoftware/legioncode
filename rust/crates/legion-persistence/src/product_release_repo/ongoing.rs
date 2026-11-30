use super::{Result, delivery, invalid};
use legion_contracts::workflow_board::release::{
    ProductReleaseCandidate, ProductReleaseCriterion, ProductReleaseDeliveryOutcomeKind,
    ProductReleaseDeliveryStatus, ProductReleaseObservationInput, ProductReleaseObservationKind,
    ProductReleasePhase,
};
use rusqlite::Connection;

pub(super) fn validate_criterion(criterion: &ProductReleaseCriterion) -> Result<()> {
    match (criterion.phase, criterion.observation_window_seconds) {
        (ProductReleasePhase::Ongoing, Some(1..=31_536_000)) => Ok(()),
        (ProductReleasePhase::Ongoing, _) => Err(invalid(
            "ongoing criteria require a bounded observation window of 1 to 31536000 seconds",
        )),
        (_, None) => Ok(()),
        _ => Err(invalid(
            "only ongoing criteria declare an observation window",
        )),
    }
}
fn timestamp(value: &str) -> Result<i64> {
    if !matches!(value.len(), 20 | 24) {
        return Err(invalid(
            "observation window requires bounded UTC timestamps",
        ));
    }
    let millis = crate::ownership::parse_iso8601_utc_millis(value)
        .ok_or_else(|| invalid("observation window requires valid UTC timestamps"))?;
    let canonical = crate::ownership::format_epoch_millis_utc(millis);
    if canonical != value && canonical.replace(".000Z", "Z") != value {
        return Err(invalid(
            "observation window requires canonical UTC millisecond timestamps",
        ));
    }
    Ok(millis)
}
pub(super) fn validate_observation(
    conn: &Connection,
    project: &str,
    candidate: &ProductReleaseCandidate,
    observation: &ProductReleaseObservationInput,
    now: &str,
) -> Result<()> {
    let criterion = candidate
        .content
        .criteria
        .iter()
        .find(|c| Some(&c.id) == observation.criterion_id.as_ref());
    let ongoing = observation.kind == ProductReleaseObservationKind::Verification
        && criterion.is_some_and(|c| c.phase == ProductReleasePhase::Ongoing);
    if !ongoing {
        return if observation.observation_window.is_none() {
            Ok(())
        } else {
            Err(invalid(
                "only ongoing verification observations carry a window",
            ))
        };
    }
    let criterion = criterion.ok_or_else(|| invalid("missing ongoing criterion"))?;
    validate_criterion(criterion)?;
    let window = observation.observation_window.as_ref().ok_or_else(|| {
        invalid("ongoing verification requires its complete delivered observation window")
    })?;
    let operations = delivery::list(conn, project)?;
    let operation = operations
        .iter()
        .find(|op| {
            op.operation_id == window.operation_id
                && op.digest == window.operation_digest
                && op.candidate_id == candidate.candidate_id
                && op.candidate_digest == candidate.digest
                && op.status == ProductReleaseDeliveryStatus::Delivered
                && op.artifact_identity == observation.artifact_identity
                && op.source_identity == observation.source_identity
                && op.destination == observation.destination
        })
        .ok_or_else(|| invalid("ongoing window requires the exact delivered operation"))?;
    let outcome = operation
        .outcomes
        .last()
        .filter(|o| {
            o.sequence == window.delivered_outcome_sequence
                && o.outcome == ProductReleaseDeliveryOutcomeKind::Delivered
        })
        .ok_or_else(|| invalid("ongoing window requires the exact delivered outcome sequence"))?;
    if window.started_at != outcome.observed_at {
        return Err(invalid(
            "ongoing window must start at the recorded delivery outcome",
        ));
    }
    validate_elapsed(criterion.observation_window_seconds, window, now)
}
pub(super) fn validate_elapsed(
    seconds: Option<u64>,
    window: &legion_contracts::workflow_board::release::ProductReleaseObservationWindow,
    now: &str,
) -> Result<()> {
    let start = timestamp(&window.started_at)?;
    let end = timestamp(&window.ended_at)?;
    let now = timestamp(now)?;
    let duration = seconds
        .filter(|s| (1..=31_536_000).contains(s))
        .and_then(|s| i64::try_from(s).ok())
        .and_then(|s| s.checked_mul(1000))
        .ok_or_else(|| invalid("invalid observation duration"))?;
    if start.checked_add(duration) != Some(end) || now < end {
        return Err(invalid(
            "ongoing observation requires the full approved elapsed window",
        ));
    }
    Ok(())
}
