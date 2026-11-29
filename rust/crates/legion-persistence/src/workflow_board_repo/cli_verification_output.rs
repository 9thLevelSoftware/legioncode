use super::{WorkflowBoardRepoError as Error, WriteTx, planned_check_claims};
pub use legion_contracts::workflow_board::{
    VerificationOutputEvidenceInput as EvidenceInput, VerificationOutputReceipt as Receipt,
    VerificationOutputSourceSubject as SourceSubject,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Serialize;
#[path = "cli_verification_output_source.rs"]
mod source;
pub use source::derive;
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "verification_output",
        source,
    }
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        &serde_json::to_vec(value).map_err(|_| blocked("Output evidence cannot encode"))?,
    ))
}
fn hash(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|v| {
        v.len() == 64
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn validate(input: &EvidenceInput) -> Result<()> {
    validate_source(&input.source)?;
    if input.command_id.trim().is_empty()
        || input.command_id.len() > 256
        || input.command_id.chars().any(char::is_control)
        || !hash(&input.request_digest)
        || input.exit_code != 0
        || input
            .stdout_digest
            .as_deref()
            .is_none_or(|value| !hash(value))
    {
        return Err(blocked(
            "Exact successful native command observation is required",
        ));
    }
    let file = |v: &legion_contracts::workflow_board::VerificationOutputFile| {
        hash(&v.sha256)
            && v.bytes <= 256 * 1024
            && (matches!(v.mode.as_str(), "100644" | "100755")
                || v.mode.strip_prefix("native:").is_some_and(|m| {
                    (3..=6).contains(&m.len()) && m.bytes().all(|b| (b'0'..=b'7').contains(&b))
                }))
    };
    if ![
        &input.checkout_digest,
        &input.runner_digest,
        &input.before_product_snapshot_digest,
        &input.after_product_snapshot_digest,
        &input.before_source_inputs_digest,
        &input.after_source_inputs_digest,
        &input.before_inventory_digest,
        &input.after_inventory_digest,
    ]
    .into_iter()
    .all(|v| hash(v))
        || input.before.as_ref().is_some_and(|v| !file(v))
        || !file(&input.after)
        || input.before.as_ref() == Some(&input.after)
        || input.before_inventory_digest == input.after_inventory_digest
        || input.integrity != "untrusted"
        || input.confidentiality != "sealed"
        || input.observed_boundary != "native-check-product-inputs-plus-exact-output/v1"
    {
        return Err(blocked(
            "Bounded exact regular-output endpoint evidence is required",
        ));
    }
    Ok(())
}
pub fn read(conn: &Connection, receipt_id: &str) -> Result<Option<Receipt>> {
    let row:Option<(String,String,String)>=conn.query_row("SELECT claim_id,card_id,record_json FROM workflow_board_verification_output_receipts WHERE receipt_id=?1",[receipt_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional().map_err(sql)?;
    row.map(|(claim, card, raw)| {
        if raw.len() > 32 * 1024 {
            return Err(blocked("Output evidence exceeds bounds"));
        }
        let record: Receipt =
            serde_json::from_str(&raw).map_err(|_| blocked("Output receipt is malformed"))?;
        if record.input.receipt_id != receipt_id
            || record.input.claim_id != claim
            || record.input.source.card_id != card
        {
            return Err(blocked("Output receipt columns differ from commitment"));
        }
        let ended = planned_check_claims::read(conn, &claim)?
            .ok_or_else(|| blocked("Output claim ancestry unavailable"))?;
        validate_historical_receipt(&record, &ended)?;
        Ok(record)
    })
    .transpose()
}
fn require_claim(claim: &planned_check_claims::Record, input: &EvidenceInput) -> Result<()> {
    let expected = &claim.subject;
    if claim.claim_id != input.claim_id
        || expected.receipt_id != input.receipt_id
        || expected.card_id != input.source.card_id
        || expected.project_id != input.source.project_id
        || expected.check_id != input.source.check_id
        || expected.card_revision != input.source.card_revision
        || expected.plan_approval_id.as_deref() != Some(input.source.plan_approval_id.as_str())
        || expected.plan_digest.as_deref() != Some(input.source.plan_digest.as_str())
        || expected.spec_digest.as_deref() != Some(input.source.spec_digest.as_str())
        || expected.argv_digest != input.source.argv_digest
        || expected.checkout_digest != input.checkout_digest
        || expected.runner_digest != input.runner_digest
        || expected.source_snapshot_digest != input.before_product_snapshot_digest
        || expected.source_inputs_digest != input.before_source_inputs_digest
        || claim
            .settlement
            .as_ref()
            .is_none_or(|end| end.state != planned_check_claims::EndState::Ended)
    {
        return Err(blocked(
            "Output evidence does not match its exact positively ended native Check",
        ));
    }
    Ok(())
}
pub fn record_native(
    conn: &Connection,
    owner: &planned_check_claims::Claim,
    input: &EvidenceInput,
    now: &str,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    let claim = planned_check_claims::require_ended_owner(conn, owner)?;
    require_claim(&claim, input)?;
    validate(input)?;
    if let Some(prior) = read(conn, &input.receipt_id)? {
        if prior.input != *input {
            return Err(blocked("Output receipt replay differs"));
        }
        tx.commit()?;
        return Ok(prior);
    }
    if planned_check_claims::has_claim_for_checkout(conn, &input.checkout_digest)? {
        return Err(blocked(
            "An unobserved Check still owns this output checkout",
        ));
    }
    if derive(conn, &input.source.card_id, &input.source.check_id)? != input.source {
        return Err(blocked(
            "Output source authority or command ordinal changed",
        ));
    }
    valid_time(now, &claim)?;
    let mut record = Receipt {
        schema_version: "legioncode-verification-output-receipt/v1".into(),
        input: input.clone(),
        claim_record_digest: claim.record_digest,
        recorded_at: now.into(),
        receipt_digest: String::new(),
    };
    record.receipt_digest = digest(&record)?;
    let raw =
        serde_json::to_string(&record).map_err(|_| blocked("Output receipt cannot encode"))?;
    if raw.len() > 32 * 1024 {
        return Err(blocked("Output receipt exceeds bounds"));
    }
    conn.execute(
        "INSERT INTO workflow_board_verification_output_receipts VALUES(?1,?2,?3,?4)",
        params![input.receipt_id, input.claim_id, input.source.card_id, raw],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(record)
}

fn valid_time(now: &str, claim: &planned_check_claims::Record) -> Result<()> {
    let now = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("Output evidence timestamp is invalid"))?;
    let ended = claim
        .settlement
        .as_ref()
        .and_then(|end| crate::ownership::parse_iso8601_utc_millis(&end.settled_at))
        .ok_or_else(|| blocked("Native Check settlement timestamp unavailable"))?;
    if now < ended {
        return Err(blocked(
            "Output evidence predates native process settlement",
        ));
    }
    Ok(())
}

fn validate_source(source: &SourceSubject) -> Result<()> {
    let path = |path: &str| {
        !path.is_empty()
            && path.len() <= 4096
            && !path.contains(['\\', ':'])
            && !path.chars().any(char::is_control)
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
    };
    let text = |value: &str| {
        !value.trim().is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control)
    };
    if source.card_revision < 1
        || source.command_index > 255
        || ![
            &source.project_id,
            &source.card_id,
            &source.plan_approval_id,
            &source.source_spec_id,
            &source.source_task_key,
            &source.task_id,
            &source.check_id,
        ]
        .into_iter()
        .all(|v| text(v))
        || ![
            &source.plan_digest,
            &source.spec_digest,
            &source.plan_mapping_digest,
            &source.source_digest,
            &source.plan_manifest_digest,
            &source.source_task_digest,
            &source.argv_digest,
            &source.task_contract_digest,
        ]
        .into_iter()
        .all(|v| hash(v))
        || !hash(&format!("sha256:{}", source.command_fingerprint))
        || !path(&source.output_path)
        || source.source_refs.is_empty()
        || source.source_refs.len() > 16
        || source
            .source_refs
            .iter()
            .any(|item| !path(&item.path) || !hash(&item.digest))
    {
        return Err(blocked("Exact output source subject is malformed"));
    }
    Ok(())
}

pub fn history(
    conn: &Connection,
    card: &str,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliVerificationOutputHistory> {
    let mut query=conn.prepare_cached("SELECT receipt_id FROM workflow_board_verification_output_receipts WHERE card_id=?1 ORDER BY rowid DESC LIMIT 9").map_err(sql)?;
    let ids: Vec<String> = query
        .query_map(params![card], |row| row.get(0))
        .map_err(sql)?
        .collect::<rusqlite::Result<_>>()
        .map_err(sql)?;
    let mut receipts = Vec::new();
    for id in ids.iter().take(8) {
        let record =
            read(conn, id)?.ok_or_else(|| blocked("Historical output receipt disappeared"))?;
        if record.input.source.card_id != card {
            return Err(blocked("Historical output receipt scope differs"));
        }
        receipts.push(record);
    }
    Ok(
        legion_contracts::workflow_board::WorkflowBoardCliVerificationOutputHistory {
            receipts,
            truncated: ids.len() > 8,
        },
    )
}

pub fn validate_historical_receipt(
    record: &Receipt,
    claim: &planned_check_claims::Record,
) -> Result<()> {
    planned_check_claims::validate_historical_record(claim)?;
    validate(&record.input)?;
    let mut unsigned = record.clone();
    unsigned.receipt_digest.clear();
    if record.schema_version != "legioncode-verification-output-receipt/v1"
        || digest(&unsigned)? != record.receipt_digest
        || serde_json::to_vec(record)
            .map_err(|_| blocked("Output receipt cannot encode"))?
            .len()
            > 32 * 1024
        || record.claim_record_digest != claim.record_digest
    {
        return Err(blocked("Historical output receipt commitment differs"));
    }
    require_claim(claim, &record.input)?;
    valid_time(&record.recorded_at, claim)
}
