use super::{Result, digest, invalid, read};
use crate::workflow_board_repo::WriteTx;
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        is_valid_argv_command,
        release::{
            ProductReleaseCandidate, ProductReleaseCriterion, ProductReleaseNativeCheck,
            ProductReleaseNativeCheckPhase, ProductReleaseNativeCheckReceipt,
            ProductReleaseObservationBoundary, ProductReleaseObservationInput,
            ProductReleaseObservationKind, ProductReleaseObservationResult, ProductReleasePhase,
            RunReleaseNativeCheckInput,
        },
    },
};
use rusqlite::{Connection, OptionalExtension as _, params};

pub fn validate_criterion(criterion: &ProductReleaseCriterion, source: &str) -> Result<()> {
    if let Some(check) = &criterion.native_check
        && (criterion.phase != ProductReleasePhase::PreDelivery
            || !source
                .strip_prefix("commit:")
                .is_some_and(super::git_integration::exact_commit)
            || !is_valid_argv_command(&check.argv)
            || !(0..=255).contains(&check.expected_exit_code)
            || check.argv.len() > 128
            || check.argv.iter().any(|arg| arg.len() > 8192)
            || check
                .expected_stdout
                .as_ref()
                .is_some_and(|text| text.len() > 65536))
    {
        return Err(invalid(
            "Native release Check requires a bounded direct argv, exact predicate and pre-delivery criterion.",
        ));
    }
    Ok(())
}
pub fn authority(conn: &Connection, actor: &str, session: &str, now: i64) -> Result<()> {
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor,
        session,
        EnvironmentScope::OrchestrationOperate,
        now,
    )
    .map_err(|error| invalid(error.to_string()))?
    {
        return Err(invalid(
            "Native release Check requires a current persisted human operate grant.",
        ));
    }
    Ok(())
}
pub fn prepare(
    conn: &Connection,
    input: &RunReleaseNativeCheckInput,
) -> Result<(ProductReleaseNativeCheck, String)> {
    let snapshot = read(conn, input.project_id.as_str())?;
    let candidate = snapshot
        .current_candidate
        .ok_or_else(|| invalid("Current release candidate required"))?;
    if snapshot.revision != input.expected_revision
        || snapshot.current_baseline_id != input.expected_baseline_id
        || !candidate.baseline_current
        || candidate.candidate_id != input.candidate_id
        || candidate.digest != input.candidate_digest
    {
        return Err(invalid("Release candidate, baseline or revision changed."));
    }
    let criterion = candidate
        .content
        .criteria
        .iter()
        .find(|criterion| criterion.id == input.criterion_id)
        .ok_or_else(|| invalid("Exact candidate criterion required"))?;
    validate_criterion(criterion, &candidate.content.source_identity)?;
    if criterion
        .access_setup
        .as_ref()
        .map_or(!criterion.access_ready, |_| {
            !super::access::validated(&candidate, criterion)
        })
    {
        return Err(invalid(
            "Native release Check requires current declared access.",
        ));
    }
    let check = criterion
        .native_check
        .clone()
        .ok_or_else(|| invalid("Criterion has no approved native Check."))?;
    if !candidate
        .content
        .source_identity
        .strip_prefix("commit:")
        .is_some_and(super::git_integration::exact_commit)
    {
        return Err(invalid(
            "Native release Check requires an exact candidate commit.",
        ));
    }
    Ok((check, candidate.content.source_identity))
}
pub fn check_digest(check: &ProductReleaseNativeCheck) -> Result<String> {
    digest(check)
}
pub fn replay(
    conn: &Connection,
    input: &RunReleaseNativeCheckInput,
    actor: &str,
    session: &str,
) -> Result<Option<ProductReleaseNativeCheckReceipt>> {
    let prior:Option<(String,String)>=conn.query_row("SELECT request_digest,receipt_json FROM product_release_native_checks WHERE project_id=?1 AND command_id=?2",params![input.project_id.as_str(),input.command_id],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
    prior
        .map(|(request, raw)| {
            if request != digest(&(input, actor, session))? {
                return Err(invalid(
                    "Native Check command identity conflicts with its original request.",
                ));
            }
            Ok(serde_json::from_str(&raw)?)
        })
        .transpose()
}
pub fn list(
    conn: &Connection,
    project: &str,
    candidate: &str,
) -> Result<Vec<ProductReleaseNativeCheckReceipt>> {
    let mut query=conn.prepare_cached("SELECT receipt_json FROM product_release_native_checks operation WHERE project_id=?1 AND candidate_id=?2 AND operation.rowid=(SELECT MAX(latest.rowid) FROM product_release_native_checks latest WHERE latest.project_id=operation.project_id AND latest.candidate_id=operation.candidate_id AND latest.criterion_id=operation.criterion_id) ORDER BY operation.rowid DESC")?;
    query
        .query_map(params![project, candidate], |row| row.get::<_, String>(0))?
        .map(|raw| Ok(serde_json::from_str(&raw?)?))
        .collect()
}
pub fn claim(
    conn: &Connection,
    input: &RunReleaseNativeCheckInput,
    actor: &str,
    session: &str,
    receipt: &ProductReleaseNativeCheckReceipt,
    now: i64,
) -> Result<()> {
    let tx = WriteTx::begin(conn)?;
    authority(conn, actor, session, now)?;
    let (check, source) = prepare(conn, input)?;
    if input.command_id.trim().is_empty()
        || input.command_id.len() > 256
        || receipt.check_digest != digest(&check)?
        || receipt.source_identity != source
        || receipt.phase != ProductReleaseNativeCheckPhase::Claimed
        || receipt.command_id != input.command_id
        || receipt.project_id != input.project_id.as_str()
        || receipt.candidate_id != input.candidate_id
        || receipt.candidate_digest != input.candidate_digest
        || receipt.criterion_id != input.criterion_id
        || Some(&receipt.baseline_id) != input.expected_baseline_id.as_ref()
        || receipt.authorized_by != actor
        || receipt.result.is_some()
    {
        return Err(invalid("Exact bounded native Check claim required"));
    }
    let count:i64=conn.query_row("SELECT COUNT(*) FROM product_release_native_checks WHERE project_id=?1 AND candidate_id=?2",params![input.project_id.as_str(),input.candidate_id],|row|row.get(0))?;
    if count >= 100 {
        return Err(invalid("Candidate native Check receipt limit reached."));
    }
    conn.execute("INSERT INTO product_release_native_checks(project_id,candidate_id,criterion_id,command_id,request_digest,checkout_digest,phase,receipt_json) VALUES(?1,?2,?3,?4,?5,?6,'claimed',?7)",params![input.project_id.as_str(),input.candidate_id,input.criterion_id,input.command_id,digest(&(input,actor,session))?,receipt.checkout_digest,serde_json::to_string(receipt)?]).map_err(|error|invalid(format!("Native Check is already claimed or an unresolved Check owns this checkout; reconcile its process before another launch: {error}")))?;
    tx.commit()?;
    Ok(())
}
pub fn complete(
    conn: &Connection,
    input: &RunReleaseNativeCheckInput,
    actor: &str,
    session: &str,
    mut receipt: ProductReleaseNativeCheckReceipt,
    now: i64,
    endpoints: impl FnOnce(&Connection) -> Result<(Option<String>, Option<String>)>,
) -> Result<ProductReleaseNativeCheckReceipt> {
    let tx = WriteTx::begin(conn)?;
    authority(conn, actor, session, now)?;
    let (check, source) = prepare(conn, input)?;
    let prior = replay(conn, input, actor, session)?
        .ok_or_else(|| invalid("Committed Check claim required"))?;
    if prior.phase != ProductReleaseNativeCheckPhase::Claimed
        || receipt.receipt_id != prior.receipt_id
        || receipt.check_digest != digest(&check)?
        || receipt.source_identity != source
        || prior.source_digest != receipt.source_digest
        || prior.runner_digest != receipt.runner_digest
        || prior.checkout_digest != receipt.checkout_digest
    {
        return Err(invalid("Exact native Check claim changed"));
    }
    (receipt.source_digest_after, receipt.runner_digest_after) = endpoints(conn)?;
    receipt.phase = ProductReleaseNativeCheckPhase::Completed;
    receipt.result = Some(classify(&check, &receipt));
    conn.execute("UPDATE product_release_native_checks SET phase='completed',receipt_json=?3 WHERE project_id=?1 AND command_id=?2 AND phase='claimed'",params![input.project_id.as_str(),input.command_id,serde_json::to_string(&receipt)?])?;
    tx.commit()?;
    Ok(receipt)
}
fn classify(
    check: &ProductReleaseNativeCheck,
    receipt: &ProductReleaseNativeCheckReceipt,
) -> ProductReleaseObservationResult {
    if receipt.source_digest_after.as_ref() != Some(&receipt.source_digest)
        || receipt.runner_digest_after.as_ref() != Some(&receipt.runner_digest)
    {
        return ProductReleaseObservationResult::Inconclusive;
    }
    let Some(exit) = receipt.exit_code else {
        return ProductReleaseObservationResult::Error;
    };
    if exit != i64::from(check.expected_exit_code)
        || check.expected_stdout.as_ref().is_some_and(|expected| {
            receipt.stdout_digest.as_deref()
                != Some(
                    crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(
                        expected.as_bytes(),
                    )
                    .as_str(),
                )
        })
    {
        ProductReleaseObservationResult::Failed
    } else {
        ProductReleaseObservationResult::Passed
    }
}
pub(crate) fn validate_observation(
    conn: &Connection,
    project: &str,
    candidate: &ProductReleaseCandidate,
    observation: &ProductReleaseObservationInput,
) -> Result<()> {
    if observation.kind != ProductReleaseObservationKind::Verification {
        return if observation.native_check_receipt_id.is_some() {
            Err(invalid("Native Check receipt is verification-only"))
        } else {
            Ok(())
        };
    }
    let criterion = candidate
        .content
        .criteria
        .iter()
        .find(|criterion| Some(&criterion.id) == observation.criterion_id.as_ref())
        .ok_or_else(|| invalid("Exact verification criterion required"))?;
    if criterion.native_check.is_none() {
        return if observation.native_check_receipt_id.is_some() {
            Err(invalid(
                "Manual criterion cannot claim native Check authority",
            ))
        } else {
            Ok(())
        };
    }
    let id = observation
        .native_check_receipt_id
        .as_deref()
        .ok_or_else(|| invalid("Governed native Check criterion requires a trusted receipt"))?;
    let receipt = latest_receipt(conn, project, &candidate.candidate_id, &criterion.id)?
        .filter(|receipt| receipt_scope_current(candidate, criterion, receipt))
        .ok_or_else(|| invalid("Trusted native Check receipt unavailable"))?;
    if receipt.receipt_id != id
        || receipt.phase != ProductReleaseNativeCheckPhase::Completed
        || receipt.result != Some(observation.result)
        || observation.boundary != ProductReleaseObservationBoundary::Real
    {
        return Err(invalid(
            "Native Check observation requires the latest exact completed receipt and result",
        ));
    }
    Ok(())
}
fn latest_receipt(
    conn: &Connection,
    project: &str,
    candidate: &str,
    criterion: &str,
) -> Result<Option<ProductReleaseNativeCheckReceipt>> {
    let raw:Option<String>=conn.query_row("SELECT receipt_json FROM product_release_native_checks WHERE project_id=?1 AND candidate_id=?2 AND criterion_id=?3 ORDER BY rowid DESC LIMIT 1",params![project,candidate,criterion],|row|row.get(0)).optional()?;
    raw.map(|raw| serde_json::from_str(&raw).map_err(Into::into))
        .transpose()
}
fn receipt_scope_current(
    candidate: &ProductReleaseCandidate,
    criterion: &ProductReleaseCriterion,
    receipt: &ProductReleaseNativeCheckReceipt,
) -> bool {
    criterion.native_check.as_ref().is_some_and(|check| {
        digest(check).is_ok_and(|digest| {
            receipt.candidate_id == candidate.candidate_id
                && receipt.candidate_digest == candidate.digest
                && receipt.baseline_id == candidate.baseline_id
                && receipt.criterion_id == criterion.id
                && receipt.check_digest == digest
                && receipt.source_identity == candidate.content.source_identity
        })
    })
}
pub(super) fn criterion_receipt_current(
    candidate: &ProductReleaseCandidate,
    criterion: &ProductReleaseCriterion,
) -> bool {
    if criterion.native_check.is_none() {
        return true;
    }
    let Some(receipt) = candidate
        .native_check_receipts
        .iter()
        .find(|receipt| receipt.criterion_id == criterion.id)
    else {
        return false;
    };
    receipt_scope_current(candidate, criterion, receipt)
        && receipt.phase == ProductReleaseNativeCheckPhase::Completed
        && super::latest_observation(
            candidate,
            ProductReleaseObservationKind::Verification,
            Some(&criterion.id),
        )
        .is_some_and(|observation| {
            observation.input.native_check_receipt_id.as_deref()
                == Some(receipt.receipt_id.as_str())
                && receipt.result == Some(observation.input.result)
        })
}
pub fn record_collector_unavailable(
    conn: &Connection,
    input: &RunReleaseNativeCheckInput,
    actor: &str,
    session: &str,
    mut receipt: ProductReleaseNativeCheckReceipt,
    settled: bool,
) -> Result<ProductReleaseNativeCheckReceipt> {
    let tx = WriteTx::begin(conn)?;
    let prior = replay(conn, input, actor, session)?
        .ok_or_else(|| invalid("Native collector claim unavailable"))?;
    if prior.phase != ProductReleaseNativeCheckPhase::Claimed
        || prior.receipt_id != receipt.receipt_id
        || prior.check_digest != receipt.check_digest
        || prior.source_digest != receipt.source_digest
        || prior.runner_digest != receipt.runner_digest
        || prior.checkout_digest != receipt.checkout_digest
    {
        return Err(invalid("Native collector no longer owns this exact claim"));
    }
    receipt.phase = if settled {
        ProductReleaseNativeCheckPhase::Settled
    } else {
        ProductReleaseNativeCheckPhase::Claimed
    };
    receipt.result = if settled {
        None
    } else {
        Some(ProductReleaseObservationResult::Error)
    };
    if !settled {
        receipt.completed_at = None;
    }
    conn.execute("UPDATE product_release_native_checks SET phase=?3,receipt_json=?4 WHERE project_id=?1 AND command_id=?2 AND phase='claimed'",params![input.project_id.as_str(),input.command_id,if settled{"settled"}else{"claimed"},serde_json::to_string(&receipt)?])?;
    tx.commit()?;
    Ok(receipt)
}

pub(super) fn unresolved_claims(
    conn: &Connection,
    project: &str,
) -> Result<(
    Vec<legion_contracts::workflow_board::release::ProductReleaseNativeCheckClaimSummary>,
    bool,
)> {
    let mut query=conn.prepare_cached("SELECT receipt_json FROM product_release_native_checks WHERE project_id=?1 AND phase='claimed' ORDER BY rowid DESC LIMIT 21")?;
    let mut claims = query
        .query_map([project], |row| row.get::<_, String>(0))?
        .map(|row| {
            let receipt: ProductReleaseNativeCheckReceipt = serde_json::from_str(&row?)?;
            Ok(
                legion_contracts::workflow_board::release::ProductReleaseNativeCheckClaimSummary {
                    receipt_id: receipt.receipt_id,
                    candidate_id: receipt.candidate_id,
                    criterion_id: receipt.criterion_id,
                    source_identity: receipt.source_identity,
                    claimed_at: receipt.claimed_at,
                },
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let truncated = claims.len() > 20;
    claims.truncate(20);
    Ok((claims, truncated))
}
