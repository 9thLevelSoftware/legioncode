use super::{
    ClaimInput, Connection, DecisionPrincipal, Outcome, Phase, Receipt, Result, Verdict, WriteTx,
    blocked, decode, digest, encode, params, sql, validation,
};
use legion_contracts::workflow_board::WorkflowBoardComponentAssuranceRunSubject;
use rusqlite::OptionalExtension;

pub struct Claim {
    receipt: Receipt,
    owner_token: String,
}
impl Claim {
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
}
pub enum ClaimAdmission {
    New(Claim),
    Replay(Receipt),
}
pub(super) fn require_no_claim(conn: &Connection, card: &str) -> Result<()> {
    let active:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_component_assurance_claims WHERE card_id=?1 AND phase='claimed')",[card],|r|r.get(0)).map_err(sql)?;
    if active {
        return Err(blocked(
            "An unobserved assurance process remains claimed and fences further dispatch",
        ));
    }
    Ok(())
}
pub fn get_receipt(conn: &Connection, id: &str) -> Result<Option<Receipt>> {
    let row:Option<(String,String,String,String,String,String)>=conn.query_row("SELECT card_id,command_id,binding_digest,checkout_digest,phase,record_json FROM workflow_board_component_assurance_claims WHERE claim_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(sql)?;
    row.map(|(card, command, binding, checkout, phase, raw)| {
        let receipt: Receipt = decode(&raw)?;
        let mut unsigned = receipt.clone();
        unsigned.receipt_digest.clear();
        let key = match receipt.phase {
            Phase::Claimed => "claimed",
            Phase::Settled => "settled",
        };
        if receipt.schema_version != "legioncode-component-assurance-receipt/v1"
            || receipt.input.claim_id != id
            || receipt.input.card_id != card
            || receipt.input.command_id != command
            || receipt.input.subject.binding_digest != binding
            || receipt.input.subject.checkout_digest != checkout
            || key != phase
            || digest(&unsigned)? != receipt.receipt_digest
            || receipt.recorded_by.trim().is_empty()
            || receipt.recorded_by_session.trim().is_empty()
            || crate::ownership::parse_iso8601_utc_millis(&receipt.claimed_at).is_none()
        {
            return Err(blocked(
                "Assurance receipt commitment or stored identity is malformed",
            ));
        }
        validation::claim_shape(&receipt.input)?;
        match (
            receipt.phase,
            receipt.outcome.as_ref(),
            receipt.settled_at.as_deref(),
        ) {
            (Phase::Claimed, None, None) => {}
            (Phase::Settled, Some(outcome), Some(at))
                if crate::ownership::parse_iso8601_utc_millis(at).is_some() =>
            {
                validation::outcome(outcome)?;
            }
            _ => return Err(blocked("Assurance receipt terminal state is inconsistent")),
        }
        Ok(receipt)
    })
    .transpose()
}

pub fn claim(
    conn: &Connection,
    input: &ClaimInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<ClaimAdmission> {
    let tx = WriteTx::begin(conn)?;
    validation::authority(conn, actor, now)?;
    validation::current_run(conn, input)?;
    let replay:Option<String>=conn.query_row("SELECT claim_id FROM workflow_board_component_assurance_claims WHERE claim_id=?1 OR command_id=?2",params![input.claim_id,input.command_id],|r|r.get(0)).optional().map_err(sql)?;
    if let Some(id) = replay {
        let receipt =
            get_receipt(conn, &id)?.ok_or_else(|| blocked("Assurance replay receipt missing"))?;
        if receipt.input != *input
            || receipt.recorded_by != actor.subject
            || receipt.recorded_by_session != actor.session
        {
            return Err(blocked("Assurance claim command identity was reused"));
        }
        tx.commit()?;
        return Ok(ClaimAdmission::Replay(receipt));
    }
    require_no_claim(conn, &input.card_id)?;
    if has_claim_for_checkout(conn, &input.subject.checkout_digest)? {
        return Err(blocked(
            "An unobserved assurance process fences this checkout",
        ));
    }
    let token = uuid::Uuid::new_v4().to_string();
    let mut receipt = Receipt {
        schema_version: "legioncode-component-assurance-receipt/v1".into(),
        input: input.clone(),
        phase: Phase::Claimed,
        outcome: None,
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
        claimed_at: now.into(),
        settled_at: None,
        receipt_digest: String::new(),
    };
    receipt.receipt_digest = digest(&receipt)?;
    conn.execute(
        "INSERT INTO workflow_board_component_assurance_claims VALUES(?1,?2,?3,?4,?5,'claimed',?6,?7)",
        params![
            input.claim_id,
            input.command_id,
            input.card_id,
            input.subject.binding_digest,
            input.subject.checkout_digest,
            digest(&token)?,
            encode(&receipt)?
        ],
    )
    .map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![input.card_id, now],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(ClaimAdmission::New(Claim {
        receipt,
        owner_token: token,
    }))
}
pub fn settle_native(
    conn: &Connection,
    claim: &Claim,
    current: &WorkflowBoardComponentAssuranceRunSubject,
    outcome: &Outcome,
    now: &str,
) -> Result<Receipt> {
    if &claim.receipt.input.subject != current {
        return Err(blocked(
            "Assurance settlement current packet or method authority changed",
        ));
    }
    settle(conn, claim, outcome, now, true)
}
/// Requires native confirmation that no process started or that the process ended.
pub fn settle_ended_unavailable(
    conn: &Connection,
    claim: &Claim,
    note: &str,
    now: &str,
) -> Result<Receipt> {
    settle(
        conn,
        claim,
        &Outcome {
            knowledge_inputs: vec![],
            result: Verdict::Unavailable,
            evidence_digest: None,
            note: note.into(),
        },
        now,
        false,
    )
}
fn settle(
    conn: &Connection,
    claim: &Claim,
    outcome: &Outcome,
    now: &str,
    current: bool,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    validation::outcome(outcome)?;
    if crate::ownership::parse_iso8601_utc_millis(now).is_none() {
        return Err(blocked("Assurance settlement timestamp invalid"));
    }
    let token = digest(&claim.owner_token)?;
    let owner:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_component_assurance_claims WHERE claim_id=?1 AND owner_token_digest=?2)",params![claim.receipt.input.claim_id,token],|r|r.get(0)).map_err(sql)?;
    if !owner {
        return Err(blocked(
            "Only the original native process owner can settle assurance",
        ));
    }
    let mut receipt = get_receipt(conn, &claim.receipt.input.claim_id)?
        .ok_or_else(|| blocked("Assurance claim unavailable"))?;
    if receipt.input != claim.receipt.input
        || receipt.recorded_by != claim.receipt.recorded_by
        || receipt.recorded_by_session != claim.receipt.recorded_by_session
    {
        return Err(blocked("Assurance claim identity changed"));
    }
    if receipt.phase == Phase::Settled {
        if receipt.outcome.as_ref() != Some(outcome) {
            return Err(blocked("Assurance settled outcome is immutable"));
        }
        tx.commit()?;
        return Ok(receipt);
    }
    if current {
        validation::authority(
            conn,
            DecisionPrincipal {
                subject: &receipt.recorded_by,
                session: &receipt.recorded_by_session,
            },
            now,
        )?;
        validation::current_run(conn, &receipt.input)?;
    }
    receipt.phase = Phase::Settled;
    receipt.outcome = Some(outcome.clone());
    receipt.settled_at = Some(now.into());
    receipt.receipt_digest.clear();
    receipt.receipt_digest = digest(&receipt)?;
    let updated=conn.execute("UPDATE workflow_board_component_assurance_claims SET phase='settled',record_json=?3 WHERE claim_id=?1 AND owner_token_digest=?2 AND phase='claimed'",params![receipt.input.claim_id,token,encode(&receipt)?]).map_err(sql)?;
    if updated != 1 {
        return Err(blocked("Assurance settlement CAS failed"));
    }
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![receipt.input.card_id, now],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(receipt)
}

pub fn has_claim_for_checkout(conn: &Connection, checkout_digest: &str) -> Result<bool> {
    if !validation::hash(checkout_digest) {
        return Err(blocked("Assurance checkout identity digest is invalid"));
    }
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_component_assurance_claims WHERE checkout_digest=?1 AND phase='claimed')",[checkout_digest],|row|row.get(0)).map_err(sql)
}

pub fn latest_receipt(
    conn: &Connection,
    card: &str,
    binding_digest: &str,
) -> Result<Option<Receipt>> {
    let id:Option<String>=conn.query_row("SELECT claim_id FROM workflow_board_component_assurance_claims WHERE card_id=?1 AND binding_digest=?2 ORDER BY rowid DESC LIMIT 1",params![card,binding_digest],|row|row.get(0)).optional().map_err(sql)?;
    id.map(|id| {
        get_receipt(conn, &id)?.ok_or_else(|| blocked("Latest assurance receipt disappeared"))
    })
    .transpose()
}
