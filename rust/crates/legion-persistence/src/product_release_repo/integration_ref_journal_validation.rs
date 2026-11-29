use super::{Input, Phase, Receipt, Result, invalid};
pub(super) fn text(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty()
        || value.trim() != value
        || value.len() > max
        || value.chars().any(char::is_control)
    {
        return Err(invalid(
            "Integration journal field is blank or outside bounds",
        ));
    }
    Ok(())
}
fn sha(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|v| {
        v.len() == 64
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
pub(super) fn input(input: &Input) -> Result<()> {
    text(input.project_id.as_str(), 256)?;
    text(&input.command_id, 256)?;
    let s = &input.subject;
    let a = &s.authority;
    for value in [&a.candidate_id, &a.baseline_id] {
        text(value, 256)?;
    }
    if [
        &a.candidate_digest,
        &a.baseline_digest,
        &a.evidence_digest,
        &s.repository_digest,
        &s.checkout_digest,
        &s.source_digest,
        &s.git_runner_digest,
    ]
    .iter()
    .any(|v| !sha(v))
        || !super::super::git_integration::exact_commit(&s.desired_commit)
        || s.expected_old_commit.as_ref().is_some_and(|old| {
            !super::super::git_integration::exact_commit(old) || old.len() != s.desired_commit.len()
        })
        || s.target_ref
            != format!(
                "refs/legioncode/integration/{}",
                crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(
                    input.project_id.as_str().as_bytes()
                )
                .trim_start_matches("sha256:")
            )
    {
        return Err(invalid(
            "Integration ref requires exact service-owned target and canonical immutable identities",
        ));
    }
    Ok(())
}
pub(super) fn phase(phase: Phase) -> Result<String> {
    serde_json::to_value(phase)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid("Invalid journal phase"))
}
pub(super) fn receipt(receipt: &Receipt) -> Result<()> {
    text(&receipt.claim_id, 256)?;
    text(&receipt.claimed_at, 128)?;
    if receipt
        .note
        .as_deref()
        .is_some_and(|v| text(v, 4096).is_err())
        || receipt.observed_commit.as_deref().is_some_and(|v| {
            !super::super::git_integration::exact_commit(v)
                || v.len() != receipt.subject.desired_commit.len()
        })
    {
        return Err(invalid("Invalid integration observation"));
    }
    if receipt.phase == Phase::Claimed {
        if receipt.observed_commit.is_some()
            || receipt.note.is_some()
            || receipt.settled_at.is_some()
        {
            return Err(invalid(
                "Unsettled integration claim cannot assert an effect",
            ));
        }
    } else {
        text(
            receipt
                .settled_at
                .as_deref()
                .ok_or_else(|| invalid("Integration result lacks settlement identity"))?,
            128,
        )?;
        if matches!(receipt.phase, Phase::Advanced | Phase::Reconciled)
            && receipt.observed_commit.as_deref() != Some(receipt.subject.desired_commit.as_str())
        {
            return Err(invalid(
                "Advanced integration requires known exact desired commit",
            ));
        }
        if receipt.phase == Phase::Reconciled
            && receipt.note.as_deref() != Some("Observed desired target; writer unknown")
        {
            return Err(invalid(
                "Reconciliation cannot claim the identity of the writer",
            ));
        }
        if receipt.phase == Phase::RefChanged
            && receipt.observed_commit.as_deref() == Some(receipt.subject.desired_commit.as_str())
        {
            return Err(invalid(
                "Ref-changed outcome cannot assert the desired advancement",
            ));
        }
    }
    Ok(())
}
