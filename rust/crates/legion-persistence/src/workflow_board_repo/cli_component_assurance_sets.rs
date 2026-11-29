use super::{
    BindInput, Binding, Connection, DecisionPrincipal, Result, WriteTx, blocked, claims, decode,
    digest, encode, params, sql, validation,
};
use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceBindSetInput as Input,
    WorkflowBoardComponentAssuranceBindingSet as Set,
};
use rusqlite::OptionalExtension;
use std::collections::BTreeSet;

fn encoded(value: &Set) -> Result<String> {
    let raw = serde_json::to_string(value).map_err(|_| blocked("Assurance set cannot encode"))?;
    if raw.len() > 256 * 1024 {
        return Err(blocked("Assurance set exceeds bounds"));
    }
    Ok(raw)
}
fn commitment(value: &Set) -> Result<String> {
    Ok(super::super::invalidation_digests::compute_prefixed_sha256(
        encoded(value)?.as_bytes(),
    ))
}
pub fn current_set(conn: &Connection, card: &str) -> Result<Option<Set>> {
    let raw:Option<(String,String)>=conn.query_row("SELECT h.set_digest,s.record_json FROM workflow_board_component_assurance_set_heads h LEFT JOIN workflow_board_component_assurance_sets s ON s.set_digest=h.set_digest AND s.card_id=h.card_id WHERE h.card_id=?1",[card],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let Some((head, raw)) = raw else {
        return Ok(None);
    };
    let singleton:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_component_assurance_heads WHERE card_id=?1)",[card],|r|r.get(0)).map_err(sql)?;
    if singleton || raw.len() > 256 * 1024 {
        return Err(blocked(
            "Assurance set has conflicting or oversized authority",
        ));
    }
    let value: Set =
        serde_json::from_str(&raw).map_err(|_| blocked("Assurance set is malformed"))?;
    let mut unsigned = value.clone();
    unsigned.set_digest.clear();
    if value.set_digest != head || commitment(&unsigned)? != head || value.input.card_id != card {
        return Err(blocked("Assurance set commitment differs"));
    }
    shape(&value.input)?;
    if value.schema_version != "legioncode-component-assurance-binding-set/v1"
        || value.members.len() != value.input.subjects.len()
    {
        return Err(blocked("Assurance set membership differs"));
    }
    let mut statement=conn.prepare("SELECT ordinal,binding_digest,criterion_id,validator_id FROM workflow_board_component_assurance_set_members WHERE set_digest=?1 ORDER BY ordinal").map_err(sql)?;
    let rows = statement
        .query_map([&head], |r| {
            Ok((
                r.get::<_, usize>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if rows.len() != value.members.len() {
        return Err(blocked("Assurance set member rows differ"));
    }
    for (ordinal, member) in value.members.iter().enumerate() {
        let subject = &value.input.subjects[ordinal];
        if member.input.subject != *subject
            || member.input.card_id != card
            || member.recorded_by != value.recorded_by
            || member.recorded_by_session != value.recorded_by_session
            || rows[ordinal]
                != (
                    ordinal,
                    member.binding_digest.clone(),
                    subject.criterion_id.clone(),
                    subject.validator_id.clone(),
                )
        {
            return Err(blocked("Assurance set member identity differs"));
        }
        let stored:String=conn.query_row("SELECT record_json FROM workflow_board_component_assurance_bindings WHERE binding_digest=?1 AND card_id=?2",params![member.binding_digest,card],|r|r.get(0)).map_err(sql)?;
        let binding: Binding = decode(&stored)?;
        let mut unsigned = binding.clone();
        unsigned.binding_digest.clear();
        validation::binding_shape(&binding.input)?;
        if &binding != member
            || binding.schema_version != "legioncode-component-assurance-binding/v1"
            || digest(&unsigned)? != member.binding_digest
        {
            return Err(blocked("Assurance member commitment differs"));
        }
    }
    Ok(Some(value))
}
fn shape(input: &Input) -> Result<()> {
    if !(2..=16).contains(&input.subjects.len())
        || input.command_id.trim().is_empty()
        || input.command_id.len() > 256
        || input
            .expected_set_digest
            .as_deref()
            .is_some_and(|v| !validation::hash(v))
        || (input.expected_set_digest.is_some() && input.expected_binding_digest.is_some())
    {
        return Err(blocked("Assurance set scope or expected head is invalid"));
    }
    let mut criteria = BTreeSet::new();
    let mut validators = BTreeSet::new();
    let first = &input.subjects[0];
    for subject in &input.subjects {
        let member = BindInput {
            command_id: input.command_id.clone(),
            card_id: input.card_id.clone(),
            expected_revision: input.expected_revision,
            expected_binding_digest: None,
            subject: subject.clone(),
        };
        validation::binding_shape(&member)?;
        if !criteria.insert(&subject.criterion_id)
            || !validators.insert(&subject.validator_id)
            || subject.source_digest != first.source_digest
            || subject.assurance_manifest_digest != first.assurance_manifest_digest
            || subject.spec_manifest_digest != first.spec_manifest_digest
            || subject.source_plan_path != first.source_plan_path
            || subject.source_plan_sha256 != first.source_plan_sha256
        {
            return Err(blocked(
                "Assurance set must preserve one exact source Plan and distinct criterion validators",
            ));
        }
    }
    Ok(())
}
pub fn bind_set(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Set> {
    let tx = WriteTx::begin(conn)?;
    validation::authority(conn, actor, now)?;
    validation::card_revision(conn, &input.card_id, input.expected_revision)?;
    shape(input)?;
    let current = current_set(conn, &input.card_id)?;
    let singleton = super::singleton_binding(conn, &input.card_id)?;
    let replay: Option<String> = conn
        .query_row(
            "SELECT record_json FROM workflow_board_component_assurance_sets WHERE command_id=?1",
            [&input.command_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    if let Some(raw) = replay {
        let prior: Set =
            serde_json::from_str(&raw).map_err(|_| blocked("Assurance set replay malformed"))?;
        if prior.input != *input
            || prior.recorded_by != actor.subject
            || prior.recorded_by_session != actor.session
            || current.as_ref() != Some(&prior)
        {
            return Err(blocked(
                "Assurance set command conflicts with exact current authority",
            ));
        }
        tx.commit()?;
        return Ok(prior);
    }
    if current.as_ref().map(|v| &v.set_digest) != input.expected_set_digest.as_ref()
        || singleton.as_ref().map(|v| &v.binding_digest) != input.expected_binding_digest.as_ref()
    {
        return Err(blocked("Assurance set head changed"));
    }
    claims::require_no_claim(conn, &input.card_id)?;
    let members = record_members(conn, input, actor, now)?;
    let mut value = Set {
        schema_version: "legioncode-component-assurance-binding-set/v1".into(),
        set_digest: String::new(),
        input: input.clone(),
        members,
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
        recorded_at: now.into(),
    };
    value.set_digest = commitment(&value)?;
    conn.execute(
        "INSERT INTO workflow_board_component_assurance_sets VALUES(?1,?2,?3,?4)",
        params![
            value.set_digest,
            input.card_id,
            input.command_id,
            encoded(&value)?
        ],
    )
    .map_err(sql)?;
    for (ordinal, member) in value.members.iter().enumerate() {
        conn.execute(
            "INSERT INTO workflow_board_component_assurance_set_members VALUES(?1,?2,?3,?4,?5)",
            params![
                value.set_digest,
                ordinal,
                member.binding_digest,
                member.input.subject.criterion_id,
                member.input.subject.validator_id
            ],
        )
        .map_err(sql)?;
    }
    conn.execute(
        "DELETE FROM workflow_board_component_assurance_heads WHERE card_id=?1",
        [&input.card_id],
    )
    .map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_component_assurance_set_heads VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET set_digest=excluded.set_digest",params![input.card_id,value.set_digest]).map_err(sql)?;
    tx.commit()?;
    Ok(value)
}

fn record_members(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Vec<Binding>> {
    let mut members = Vec::new();
    for subject in &input.subjects {
        let mut member = Binding {
            schema_version: "legioncode-component-assurance-binding/v1".into(),
            binding_digest: String::new(),
            input: BindInput {
                command_id: uuid::Uuid::new_v4().to_string(),
                card_id: input.card_id.clone(),
                expected_revision: input.expected_revision,
                expected_binding_digest: None,
                subject: subject.clone(),
            },
            recorded_by: actor.subject.into(),
            recorded_by_session: actor.session.into(),
            recorded_at: now.into(),
        };
        member.binding_digest = digest(&member)?;
        conn.execute(
            "INSERT INTO workflow_board_component_assurance_bindings VALUES(?1,?2,?3,?4)",
            params![
                member.binding_digest,
                input.card_id,
                member.input.command_id,
                encode(&member)?
            ],
        )
        .map_err(sql)?;
        members.push(member);
    }
    Ok(members)
}
