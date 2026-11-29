use super::{WorkflowBoardRepoError as Error, WriteTx};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, Error>;
#[cfg(test)]
#[path = "planned_check_claims_tests.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub project_id: String,
    pub card_id: String,
    pub check_id: String,
    pub receipt_id: String,
    pub checkout_digest: String,
    pub card_revision: i64,
    pub plan_approval_id: Option<String>,
    pub plan_digest: Option<String>,
    pub spec_digest: Option<String>,
    pub argv_digest: String,
    pub source_snapshot_digest: String,
    pub source_inputs_digest: String,
    pub runner_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndState {
    NeverStarted,
    Ended,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub state: EndState,
    pub note: String,
    pub settled_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub schema_version: String,
    pub claim_id: String,
    pub subject: Subject,
    pub host_epoch: String,
    pub claimed_at: String,
    pub settlement: Option<Settlement>,
    pub record_digest: String,
}
pub struct Claim {
    record: Record,
    owner_token: String,
}
impl Claim {
    pub fn record(&self) -> &Record {
        &self.record
    }
}
pub enum Admission {
    New(Claim),
    Replay(Record),
}
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "planned_check_claim",
        source,
    }
}
fn text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
fn hash(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|h| {
        h.len() == 64
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn subject(value: &Subject) -> Result<()> {
    if value
        .plan_approval_id
        .as_deref()
        .is_some_and(|v| !text(v, 256))
        || [&value.plan_digest, &value.spec_digest]
            .iter()
            .any(|v| v.as_deref().is_some_and(|v| !hash(v)))
        || value.card_revision < 1
        || [
            &value.project_id,
            &value.card_id,
            &value.check_id,
            &value.receipt_id,
        ]
        .iter()
        .any(|v| !text(v, 256))
        || [
            &value.checkout_digest,
            &value.argv_digest,
            &value.source_snapshot_digest,
            &value.source_inputs_digest,
            &value.runner_digest,
        ]
        .iter()
        .any(|v| !hash(v))
    {
        return Err(blocked("Planned Check claim subject is malformed"));
    }
    Ok(())
}
fn timestamp(value: &str) -> bool {
    crate::ownership::parse_iso8601_utc_millis(value).is_some()
}
fn encode(record: &Record) -> Result<String> {
    let raw =
        serde_json::to_string(record).map_err(|_| blocked("Planned Check claim cannot encode"))?;
    if raw.len() > 8192 {
        return Err(blocked("Planned Check claim exceeds bounds"));
    }
    Ok(raw)
}
fn digest(record: &Record) -> Result<String> {
    let mut unsigned = record.clone();
    unsigned.record_digest.clear();
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        encode(&unsigned)?.as_bytes(),
    ))
}
fn token_digest(token: &str) -> String {
    super::invalidation_digests::compute_prefixed_sha256(token.as_bytes())
}
fn validate(record: &Record) -> Result<()> {
    subject(&record.subject)?;
    if record.schema_version != "legioncode-planned-check-claim/v1"
        || !text(&record.claim_id, 256)
        || !text(&record.host_epoch, 256)
        || !timestamp(&record.claimed_at)
        || digest(record)? != record.record_digest
    {
        return Err(blocked("Planned Check claim commitment is malformed"));
    }
    if let Some(end) = &record.settlement {
        let start = crate::ownership::parse_iso8601_utc_millis(&record.claimed_at);
        let finish = crate::ownership::parse_iso8601_utc_millis(&end.settled_at);
        if !text(&end.note, 2048) || finish.is_none() || finish < start {
            return Err(blocked("Planned Check settlement is malformed"));
        }
    }
    Ok(())
}
pub fn read(conn: &Connection, id: &str) -> Result<Option<Record>> {
    let row:Option<(String,String,String,String,String,String)>=conn.query_row("SELECT receipt_id,card_id,checkout_digest,owner_token_digest,phase,record_json FROM workflow_board_planned_check_claims WHERE claim_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(sql)?;
    row.map(|(receipt, card, checkout, owner, phase, raw)| {
        if raw.len() > 8192 {
            return Err(blocked("Planned Check claim exceeds bounds"));
        }
        let record: Record =
            serde_json::from_str(&raw).map_err(|_| blocked("Planned Check claim is malformed"))?;
        validate(&record)?;
        if record.claim_id != id
            || record.subject.receipt_id != receipt
            || record.subject.card_id != card
            || record.subject.checkout_digest != checkout
            || !hash(&owner)
            || phase
                != if record.settlement.is_some() {
                    "settled"
                } else {
                    "claimed"
                }
        {
            return Err(blocked(
                "Planned Check claim columns disagree with commitment",
            ));
        }
        Ok(record)
    })
    .transpose()
}
pub fn claim(
    conn: &Connection,
    id: &str,
    input: &Subject,
    epoch: &str,
    now: &str,
) -> Result<Admission> {
    subject(input)?;
    if !text(id, 256) || !text(epoch, 256) || !timestamp(now) {
        return Err(blocked("Planned Check claim identity is malformed"));
    }
    let tx = WriteTx::begin(conn)?;
    if let Some(prior) = read(conn, id)? {
        if prior.subject != *input || prior.host_epoch != epoch {
            return Err(blocked("Planned Check claim identity was reused"));
        }
        tx.commit()?;
        return Ok(Admission::Replay(prior));
    }
    if has_claim_for_checkout(conn, &input.checkout_digest)? {
        return Err(blocked(
            "An unobserved planned Check process still owns this checkout",
        ));
    }
    let token = uuid::Uuid::new_v4().to_string();
    let mut record = Record {
        schema_version: "legioncode-planned-check-claim/v1".into(),
        claim_id: id.into(),
        subject: input.clone(),
        host_epoch: epoch.into(),
        claimed_at: now.into(),
        settlement: None,
        record_digest: String::new(),
    };
    record.record_digest = digest(&record)?;
    conn.execute(
        "INSERT INTO workflow_board_planned_check_claims VALUES(?1,?2,?3,?4,?5,'claimed',?6)",
        params![
            id,
            input.receipt_id,
            input.card_id,
            input.checkout_digest,
            token_digest(&token),
            encode(&record)?
        ],
    )
    .map_err(sql)?;
    touch(conn, input, now)?;
    tx.commit()?;
    Ok(Admission::New(Claim {
        record,
        owner_token: token,
    }))
}
/// Only the retained native owner may attest that no subprocess started or that it ended.
pub fn settle(
    conn: &Connection,
    owner: &Claim,
    state: EndState,
    note: &str,
    now: &str,
) -> Result<Record> {
    let tx = WriteTx::begin(conn)?;
    let mut record = read(conn, &owner.record.claim_id)?
        .ok_or_else(|| blocked("Planned Check claim is missing"))?;
    let authentic:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_planned_check_claims WHERE claim_id=?1 AND owner_token_digest=?2)",params![owner.record.claim_id,token_digest(&owner.owner_token)],|r|r.get(0)).map_err(sql)?;
    if !authentic
        || record.subject != owner.record.subject
        || record.host_epoch != owner.record.host_epoch
        || record.claimed_at != owner.record.claimed_at
    {
        return Err(blocked(
            "Only the original exact native Check owner can settle",
        ));
    }
    let end = Settlement {
        state,
        note: note.into(),
        settled_at: now.into(),
    };
    if let Some(prior) = &record.settlement {
        if prior != &end {
            return Err(blocked("Planned Check settlement is immutable"));
        }
        tx.commit()?;
        return Ok(record);
    }
    record.settlement = Some(end);
    record.record_digest = digest(&record)?;
    validate(&record)?;
    let changed=conn.execute("UPDATE workflow_board_planned_check_claims SET phase='settled',record_json=?3 WHERE claim_id=?1 AND owner_token_digest=?2 AND phase='claimed'",params![record.claim_id,token_digest(&owner.owner_token),encode(&record)?]).map_err(sql)?;
    if changed != 1 {
        return Err(blocked("Planned Check settlement CAS failed"));
    }
    touch(conn, &record.subject, now)?;
    tx.commit()?;
    Ok(record)
}
fn touch(conn: &Connection, subject: &Subject, now: &str) -> Result<()> {
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![subject.card_id, now],
    )
    .map_err(sql)?;
    Ok(())
}
pub fn has_claim_for_checkout(conn: &Connection, checkout: &str) -> Result<bool> {
    if !hash(checkout) {
        return Err(blocked("Planned Check checkout identity is malformed"));
    }
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_planned_check_claims WHERE checkout_digest=?1 AND phase='claimed')",[checkout],|r|r.get(0)).map_err(sql)
}

pub(in crate::workflow_board_repo) fn require_ended_owner(
    conn: &Connection,
    owner: &Claim,
) -> Result<Record> {
    let record = read(conn, &owner.record.claim_id)?
        .ok_or_else(|| blocked("Planned Check owner is unavailable"))?;
    let authentic:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_planned_check_claims WHERE claim_id=?1 AND owner_token_digest=?2)",params![owner.record.claim_id,token_digest(&owner.owner_token)],|row|row.get(0)).map_err(sql)?;
    let latest:String=conn.query_row("SELECT claim_id FROM workflow_board_planned_check_claims WHERE checkout_digest=?1 ORDER BY rowid DESC LIMIT 1",[&record.subject.checkout_digest],|row|row.get(0)).map_err(sql)?;
    if latest != record.claim_id
        || !authentic
        || record.subject != owner.record.subject
        || record.host_epoch != owner.record.host_epoch
        || record.claimed_at != owner.record.claimed_at
        || record
            .settlement
            .as_ref()
            .is_none_or(|end| end.state != EndState::Ended)
    {
        return Err(blocked(
            "Exact retained native owner and positively ended Check are required",
        ));
    }
    Ok(record)
}

pub fn validate_historical_record(record: &Record) -> Result<()> {
    validate(record)
}
