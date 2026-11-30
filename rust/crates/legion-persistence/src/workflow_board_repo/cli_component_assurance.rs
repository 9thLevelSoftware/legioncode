use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
pub use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceBindInput as BindInput,
    WorkflowBoardComponentAssuranceBinding as Binding,
    WorkflowBoardComponentAssuranceClaimInput as ClaimInput,
    WorkflowBoardComponentAssuranceOutcome as Outcome,
    WorkflowBoardComponentAssurancePhase as Phase,
    WorkflowBoardComponentAssuranceReceipt as Receipt,
    WorkflowBoardComponentAssuranceVerdict as Verdict,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
type Result<T> = std::result::Result<T, Error>;
#[path = "cli_component_assurance_claims.rs"]
mod claims;
#[path = "cli_component_assurance_sets.rs"]
mod sets;
#[path = "cli_component_assurance_validation.rs"]
mod validation;
pub use claims::{
    Claim, ClaimAdmission, claim, get_receipt, has_claim_for_checkout, latest_receipt,
    settle_ended_unavailable, settle_native,
};
pub use sets::{bind_set, current_set};
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "component_assurance",
        source,
    }
}
fn encode(value: &impl Serialize) -> Result<String> {
    let raw =
        serde_json::to_string(value).map_err(|_| blocked("Assurance record cannot encode"))?;
    if raw.len() > 32 * 1024 {
        return Err(blocked("Assurance record exceeds bounds"));
    }
    Ok(raw)
}
fn decode<T: DeserializeOwned>(raw: &str) -> Result<T> {
    if raw.len() > 32 * 1024 {
        return Err(blocked("Assurance record exceeds bounds"));
    }
    serde_json::from_str(raw).map_err(|_| blocked("Assurance record is malformed"))
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        encode(value)?.as_bytes(),
    ))
}

pub fn current_binding(conn: &Connection, card: &str) -> Result<Option<Binding>> {
    if current_set(conn, card)?.is_some() {
        return Ok(None);
    }
    singleton_binding(conn, card)
}
pub fn current_bindings(conn: &Connection, card: &str) -> Result<Vec<Binding>> {
    if let Some(set) = current_set(conn, card)? {
        return Ok(set.members);
    }
    Ok(singleton_binding(conn, card)?.into_iter().collect())
}
pub fn binding_by_digest(conn: &Connection, card: &str, wanted: &str) -> Result<Option<Binding>> {
    Ok(current_bindings(conn, card)?
        .into_iter()
        .find(|binding| binding.binding_digest == wanted))
}
fn singleton_binding(conn: &Connection, card: &str) -> Result<Option<Binding>> {
    let raw:Option<(String,String)>=conn.query_row("SELECT h.binding_digest,b.record_json FROM workflow_board_component_assurance_heads h JOIN workflow_board_component_assurance_bindings b USING(binding_digest) WHERE h.card_id=?1 AND b.card_id=h.card_id",[card],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    raw.map(|(head, raw)| {
        let binding: Binding = decode(&raw)?;
        let mut unsigned = binding.clone();
        unsigned.binding_digest.clear();
        if binding.schema_version != "legioncode-component-assurance-binding/v1"
            || binding.input.card_id != card
            || binding.binding_digest != head
            || digest(&unsigned)? != binding.binding_digest
        {
            return Err(blocked("Assurance binding commitment is malformed"));
        }
        validation::binding_shape(&binding.input)?;
        Ok(binding)
    })
    .transpose()
}
pub fn bind(
    conn: &Connection,
    input: &BindInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Binding> {
    let tx = WriteTx::begin(conn)?;
    validation::authority(conn, actor, now)?;
    validation::binding_shape(input)?;
    if current_set(conn, &input.card_id)?.is_some() {
        return Err(blocked(
            "Replace an Assurance set only through an explicit complete set binding",
        ));
    }
    validation::card_revision(conn, &input.card_id, input.expected_revision)?;
    let current = current_binding(conn, &input.card_id)?;
    let replay:Option<String>=conn.query_row("SELECT record_json FROM workflow_board_component_assurance_bindings WHERE command_id=?1",[&input.command_id],|r|r.get(0)).optional().map_err(sql)?;
    if let Some(raw) = replay {
        let prior: Binding = decode(&raw)?;
        if prior.input != *input
            || prior.recorded_by != actor.subject
            || prior.recorded_by_session != actor.session
            || current.as_ref().map(|b| &b.binding_digest) != Some(&prior.binding_digest)
        {
            return Err(blocked(
                "Assurance binding command conflicts with current exact authority",
            ));
        }
        tx.commit()?;
        return Ok(prior);
    }
    if current.as_ref().map(|b| &b.binding_digest) != input.expected_binding_digest.as_ref() {
        return Err(blocked("Assurance binding head changed"));
    }
    claims::require_no_claim(conn, &input.card_id)?;
    let mut binding = Binding {
        schema_version: "legioncode-component-assurance-binding/v1".into(),
        binding_digest: String::new(),
        input: input.clone(),
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
        recorded_at: now.into(),
    };
    binding.binding_digest = digest(&binding)?;
    conn.execute(
        "INSERT INTO workflow_board_component_assurance_bindings VALUES(?1,?2,?3,?4)",
        params![
            binding.binding_digest,
            input.card_id,
            input.command_id,
            encode(&binding)?
        ],
    )
    .map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_component_assurance_heads VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET binding_digest=excluded.binding_digest",params![input.card_id,binding.binding_digest]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![input.card_id, now],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(binding)
}

#[cfg(test)]
#[path = "cli_component_assurance_tests.rs"]
mod tests;
