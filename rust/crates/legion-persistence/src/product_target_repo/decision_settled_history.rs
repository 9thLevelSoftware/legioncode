use super::{Result, Scope, ScopeKey, canonical_digest, invalid};
use legion_contracts::workflow_board::product::{
    ProductSettledDecisionRevisionHistory as History,
    ProductSettledDecisionRevisionStatus as Status,
    ProductSettledDecisionRevisionSummary as Record,
};
use std::collections::{BTreeMap, BTreeSet};
#[path = "decision_settled_capture.rs"]
mod capture;
pub(super) use capture::export;
pub(super) const MAX_RECORDS: usize = 128;
pub(super) const MAX_BYTES: usize = 128 * 1024;
const MAX_ROW_BYTES: usize = 8 * 1024;
const MAX_SAFE: u64 = 9_007_199_254_740_991;

pub(super) fn identity(record: &Record) -> Result<String> {
    canonical_digest(&(
        "product-settled-decision-revision/v1",
        (
            &record.source_project_id,
            &record.baseline_id,
            &record.baseline_digest,
            &record.card_id,
            &record.decision_id,
            &record.proposal_id,
            record.source_revision,
        ),
        (
            record.status,
            &record.previous_answer_digest,
            &record.proposed_answer_digest,
            &record.reason_digest,
            &record.source_binding_digest,
            &record.impact_digest,
            &record.proposal_digest,
        ),
        (
            &record.proposed_by,
            &record.proposed_at,
            &record.settled_by,
            &record.settled_at,
            record.accepted_revision,
        ),
    ))
}

fn text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.len() <= max
        && !value.chars().any(char::is_control)
}
fn digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hash| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}
fn timestamp(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if !text(value, 128)
        || !value.is_ascii()
        || !(20..=24).contains(&bytes.len())
        || !value.ends_with('Z')
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    if ![
        &bytes[0..4],
        &bytes[5..7],
        &bytes[8..10],
        &bytes[11..13],
        &bytes[14..16],
        &bytes[17..19],
    ]
    .iter()
    .all(|part| part.iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let year: u32 = value[0..4].parse().ok()?;
    let month: usize = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    if year == 0 || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day == 0 || day > days[month - 1] {
        return None;
    }
    if bytes.len() > 20
        && (bytes[19] != b'.' || !bytes[20..bytes.len() - 1].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    crate::ownership::parse_iso8601_utc_millis(value)
}

pub(super) fn scoped(scopes: &BTreeMap<ScopeKey, Scope>, record: &Record, local: bool) -> bool {
    scopes.values().any(|scope| {
        (!local || scope.local)
            && scope.key.0 == record.source_project_id
            && scope.key.1 == record.baseline_id
            && scope.key.2 == record.baseline_digest
            && scope.key.4 == record.card_id
            && scope.key.5 == record.decision_id
    })
}

pub(super) fn validate_record(record: &Record) -> Result<()> {
    let dates = timestamp(&record.proposed_at).zip(timestamp(&record.settled_at));
    if [
        &record.source_project_id,
        &record.card_id,
        &record.decision_id,
        &record.proposal_id,
    ]
    .iter()
    .any(|value| !text(value, 128))
        || [&record.baseline_id, &record.proposed_by, &record.settled_by]
            .iter()
            .any(|value| !text(value, 256))
        || [
            &record.baseline_digest,
            &record.previous_answer_digest,
            &record.proposed_answer_digest,
            &record.reason_digest,
            &record.source_binding_digest,
            &record.impact_digest,
            &record.proposal_digest,
            &record.identity_digest,
        ]
        .iter()
        .any(|value| !digest(value))
        || record.source_revision == 0
        || record.source_revision > MAX_SAFE
        || record
            .accepted_revision
            .is_some_and(|revision| revision > MAX_SAFE)
        || dates.is_none_or(|(before, after)| after < before)
        || record.previous_answer_digest == record.proposed_answer_digest
        || serde_json::to_vec(record)?.len() > MAX_ROW_BYTES
        || record.identity_digest != identity(record)?
    {
        return Err(invalid(
            "invalid passive settled decision revision identity",
        ));
    }
    match record.status {
        Status::Accepted if record.accepted_revision == record.source_revision.checked_add(1) => {
            Ok(())
        }
        Status::Withdrawn if record.accepted_revision.is_none() => Ok(()),
        _ => Err(invalid(
            "settled decision revision disposition differs from source revision",
        )),
    }
}

pub(super) fn validate(history: &History, scopes: &BTreeMap<ScopeKey, Scope>) -> Result<()> {
    if history.schema_version != 1
        || history.records_truncated
        || history.record_count != history.records.len() as u64
        || history.records.len() > MAX_RECORDS
        || history.omitted_record_count > MAX_SAFE
        || (history.records.is_empty() && history.omitted_record_count == 0)
        || serde_json::to_vec(history)?.len() > MAX_BYTES
    {
        return Err(invalid(
            "invalid passive settled decision revision boundary",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut previous = None;
    for record in &history.records {
        let key = (&record.source_project_id, &record.proposal_id);
        if !seen.insert(key)
            || previous.is_some_and(|previous| previous >= key)
            || !scoped(scopes, record, false)
        {
            return Err(invalid("unbound or duplicate settled decision revision"));
        }
        previous = Some(key);
        validate_record(record)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "decision_settled_history_tests.rs"]
mod tests;
