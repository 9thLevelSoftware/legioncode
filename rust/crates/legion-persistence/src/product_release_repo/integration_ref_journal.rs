use super::{Result, digest, invalid};
use crate::workflow_board_repo::WriteTx;
use legion_contracts::workflow_board::{
    ProductAdvanceIntegrationRefInput as Input, ProductIntegrationRefPhase as Phase,
    ProductIntegrationRefReceipt as Receipt,
};
use rusqlite::{Connection, OptionalExtension, params};
#[path = "integration_ref_journal_recovery.rs"]
mod recovery;
#[path = "integration_ref_journal_validation.rs"]
mod validation;
pub use recovery::{
    Pending, ReconcileInput, get_for_project, pending_for_project, recently_reconciled,
    reconcile_observed, unresolved,
};

pub struct Claim {
    receipt: Receipt,
    owner_token: String,
}
impl Claim {
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
}
pub enum Admission {
    New(Claim),
    Replay(Receipt),
}
struct Stored {
    request: String,
    owner: String,
    receipt: Receipt,
    root: Option<std::path::PathBuf>,
}
fn signed(mut receipt: Receipt) -> Result<Receipt> {
    receipt.receipt_digest.clear();
    receipt.receipt_digest = digest(&receipt)?;
    Ok(receipt)
}
fn load(conn: &Connection, id: &str) -> Result<Option<Stored>> {
    let record=conn.query_row("SELECT project_id,command_id,actor,session_id,request_digest,owner_token_digest,phase,repository_digest,target_ref,record_json,root_path FROM product_integration_ref_journal WHERE claim_id=?1",[id],|row| {
        let raw:String=row.get(9)?;
        Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,String>(4)?,row.get::<_,String>(5)?,row.get::<_,String>(6)?,row.get::<_,String>(7)?,row.get::<_,String>(8)?,raw,row.get::<_,Option<String>>(10)?))
    }).optional()?;
    record
        .map(
            |(
                project,
                command,
                actor,
                session,
                request,
                owner,
                phase,
                repository,
                target,
                raw,
                root,
            )| {
                if raw.len() > 32768 {
                    return Err(invalid("Integration journal record exceeds bounds"));
                }
                let receipt: Receipt = serde_json::from_str(&raw)?;
                let input = Input {
                    project_id: legion_contracts::ids::ProjectId::new(&project)
                        .map_err(|_| invalid("Invalid journal project"))?,
                    command_id: command.clone(),
                    subject: receipt.subject.clone(),
                };
                validation::input(&input)?;
                validation::receipt(&receipt)?;
                if receipt.claim_id != id
                    || signed(receipt.clone())? != receipt
                    || digest(&(&input, &actor, &session))? != request
                    || validation::phase(receipt.phase)? != phase
                    || receipt.subject.repository_digest != repository
                    || receipt.subject.target_ref != target
                {
                    return Err(invalid("Integration journal identity changed"));
                }
                Ok(Stored {
                    request,
                    owner,
                    receipt,
                    root: root.map(std::path::PathBuf::from),
                })
            },
        )
        .transpose()
}
pub fn get(conn: &Connection, id: &str) -> Result<Option<Receipt>> {
    Ok(load(conn, id)?.map(|row| row.receipt))
}
pub fn current(conn: &Connection, repository: &str, target: &str) -> Result<Option<Receipt>> {
    let id:Option<String>=conn.query_row("SELECT claim_id FROM product_integration_ref_journal WHERE repository_digest=?1 AND target_ref=?2 AND phase IN ('claimed','inDoubt')",params![repository,target],|r|r.get(0)).optional()?;
    id.map(|id| get(conn, &id)?.ok_or_else(|| invalid("Integration journal claim disappeared")))
        .transpose()
}
pub fn latest(conn: &Connection, project: &str, target: &str) -> Result<Option<Receipt>> {
    let id:Option<String>=conn.query_row("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND target_ref=?2 ORDER BY rowid DESC LIMIT 1",params![project,target],|r|r.get(0)).optional()?;
    id.map(|id| get(conn, &id)?.ok_or_else(|| invalid("Integration journal claim disappeared")))
        .transpose()
}
pub fn replay(
    conn: &Connection,
    input: &Input,
    actor: &str,
    session: &str,
    now_ms: i64,
) -> Result<Option<Receipt>> {
    validation::input(input)?;
    super::native_check::authority(conn, actor, session, now_ms)?;
    let prior:Option<String>=conn.query_row("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND command_id=?2",params![input.project_id.as_str(),input.command_id],|r|r.get(0)).optional()?;
    prior
        .map(|id| {
            let prior =
                load(conn, &id)?.ok_or_else(|| invalid("Integration replay disappeared"))?;
            if prior.request != digest(&(input, actor, session))? {
                return Err(invalid(
                    "Integration command belongs to another exact request or actor",
                ));
            }
            Ok(prior.receipt)
        })
        .transpose()
}
pub fn begin(
    conn: &Connection,
    input: &Input,
    actor: &str,
    session: &str,
    now_ms: i64,
    now: &str,
) -> Result<Admission> {
    begin_inner(conn, input, actor, session, None, now_ms, now)
}
pub fn begin_at(
    conn: &Connection,
    input: &Input,
    actor: &str,
    session: &str,
    canonical_root: &std::path::Path,
    now_ms: i64,
    now: &str,
) -> Result<Admission> {
    let root = canonical_root
        .to_str()
        .filter(|root| {
            root.len() <= 4096
                && canonical_root.is_absolute()
                && !canonical_root
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
        })
        .ok_or_else(|| {
            invalid("Integration root must be an absolute service-owned canonical path")
        })?;
    begin_inner(conn, input, actor, session, Some(root), now_ms, now)
}
fn begin_inner(
    conn: &Connection,
    input: &Input,
    actor: &str,
    session: &str,
    root: Option<&str>,
    now_ms: i64,
    now: &str,
) -> Result<Admission> {
    validation::input(input)?;
    validation::text(now, 128)?;
    validation::text(actor, 256)?;
    validation::text(session, 256)?;
    let tx = WriteTx::begin(conn)?;
    super::native_check::authority(conn, actor, session, now_ms)?;
    let request = digest(&(input, actor, session))?;
    let prior:Option<String>=conn.query_row("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND command_id=?2",params![input.project_id.as_str(),input.command_id],|r|r.get(0)).optional()?;
    if let Some(id) = prior {
        let prior = load(conn, &id)?.ok_or_else(|| invalid("Integration replay disappeared"))?;
        if prior.request != request {
            return Err(invalid(
                "Integration command belongs to another exact request or actor",
            ));
        }
        tx.commit()?;
        return Ok(Admission::Replay(prior.receipt));
    }
    if current(
        conn,
        &input.subject.repository_digest,
        &input.subject.target_ref,
    )?
    .is_some()
    {
        return Err(invalid(
            "Integration target remains claimed or in doubt; no retry is authorized",
        ));
    }
    let owner_token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let receipt = signed(Receipt {
        claim_id: format!("integration-{}", uuid::Uuid::new_v4()),
        receipt_digest: String::new(),
        subject: input.subject.clone(),
        phase: Phase::Claimed,
        observed_commit: None,
        note: None,
        claimed_at: now.into(),
        settled_at: None,
    })?;
    conn.execute("INSERT INTO product_integration_ref_journal VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'claimed',?10,?11)",params![receipt.claim_id,input.project_id.as_str(),input.command_id,input.subject.repository_digest,input.subject.target_ref,request,actor,session,digest(&owner_token)?,serde_json::to_string(&receipt)?,root])?;
    tx.commit()?;
    Ok(Admission::New(Claim {
        receipt,
        owner_token,
    }))
}
pub fn finish(
    conn: &Connection,
    claim: &Claim,
    phase: Phase,
    observed: Option<&str>,
    note: Option<&str>,
    now: &str,
) -> Result<Receipt> {
    validation::text(now, 128)?;
    let tx = WriteTx::begin(conn)?;
    let prior = load(conn, &claim.receipt.claim_id)?
        .ok_or_else(|| invalid("Integration claim unavailable"))?;
    if prior.owner != digest(&claim.owner_token)? || prior.receipt.subject != claim.receipt.subject
    {
        return Err(invalid(
            "Only the original integration process owner can settle this claim",
        ));
    }
    if matches!(phase, Phase::Claimed | Phase::Reconciled) {
        return Err(invalid(
            "Integration settlement requires a known or explicitly in-doubt outcome",
        ));
    }
    if prior.receipt.phase != Phase::Claimed {
        if prior.receipt.phase != phase
            || prior.receipt.observed_commit.as_deref() != observed
            || prior.receipt.note.as_deref() != note
        {
            return Err(invalid(
                "Integration result is immutable; no retry or promotion is authorized",
            ));
        }
        tx.commit()?;
        return Ok(prior.receipt);
    }
    let mut receipt = prior.receipt;
    receipt.phase = phase;
    receipt.observed_commit = observed.map(str::to_owned);
    receipt.note = note.map(str::to_owned);
    receipt.settled_at = Some(now.into());
    validation::receipt(&receipt)?;
    let receipt = signed(receipt)?;
    let changed=conn.execute("UPDATE product_integration_ref_journal SET phase=?2,record_json=?3 WHERE claim_id=?1 AND phase='claimed'",params![receipt.claim_id,validation::phase(phase)?,serde_json::to_string(&receipt)?])?;
    if changed != 1 {
        return Err(invalid("Integration claim changed before settlement"));
    }
    tx.commit()?;
    Ok(receipt)
}
#[cfg(test)]
#[path = "integration_ref_journal_tests.rs"]
mod tests;
