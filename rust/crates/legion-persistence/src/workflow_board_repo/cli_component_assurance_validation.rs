use super::{
    BindInput, ClaimInput, Connection, DecisionPrincipal, Outcome, Result, Verdict, blocked,
    params, sql,
};
use legion_contracts::permissions::EnvironmentScope;
pub(super) fn authority(conn: &Connection, actor: DecisionPrincipal<'_>, now: &str) -> Result<()> {
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("Assurance timestamp is invalid"))?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        millis,
    )
    .map_err(|_| blocked("Assurance authority unavailable"))?
    {
        return Err(blocked(
            "Assurance requires current authenticated human operate authority",
        ));
    }
    Ok(())
}
fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256
}
pub(super) fn hash(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(raw_hash)
}
fn raw_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn card_revision(conn: &Connection, card: &str, revision: u64) -> Result<()> {
    let row = super::super::cards::load_card_row(conn, card)?;
    if row.archived_at.is_some() || u64::try_from(row.revision).ok() != Some(revision) {
        return Err(blocked("Assurance card revision is stale or archived"));
    }
    Ok(())
}
pub(super) fn binding_shape(input: &BindInput) -> Result<()> {
    let s = &input.subject;
    if ![
        &input.card_id,
        &input.command_id,
        &s.source_method_key,
        &s.criterion_id,
        &s.method_id,
        &s.validator_id,
        &s.asset_entry_id,
    ]
    .into_iter()
    .all(|v| text(v))
        || ![
            &s.source_digest,
            &s.assurance_manifest_digest,
            &s.spec_manifest_digest,
        ]
        .into_iter()
        .all(|v| hash(v))
        || ![
            &s.source_plan_sha256,
            &s.source_method_sha256,
            &s.asset_entry_digest,
        ]
        .into_iter()
        .all(|v| raw_hash(v) || hash(v))
        || input
            .expected_binding_digest
            .as_deref()
            .is_some_and(|v| !hash(v))
        || !legion_contracts::workflow_board::is_valid_non_git_artifact_key(&s.source_plan_path)
        || s.source_plan_path.len() > 1024
        || input.expected_revision > i64::MAX as u64
    {
        return Err(blocked(
            "Assurance source binding identity or bounds are invalid",
        ));
    }
    Ok(())
}
pub(super) fn claim_shape(input: &ClaimInput) -> Result<()> {
    let s = &input.subject;
    if ![
        &input.claim_id,
        &input.command_id,
        &input.card_id,
        &s.plan_approval_id,
        &s.method_epoch,
    ]
    .into_iter()
    .all(|v| text(v))
        || ![
            &s.binding_digest,
            &s.native_plan_digest,
            &s.checkout_digest,
            &s.source_snapshot_digest,
        ]
        .into_iter()
        .all(|v| hash(v))
        || !(raw_hash(&s.packet_digest) || hash(&s.packet_digest))
        || s.card_revision > i64::MAX as u64
    {
        return Err(blocked("Assurance claim identity or bounds are invalid"));
    }
    Ok(())
}
pub(super) fn current_run(conn: &Connection, input: &ClaimInput) -> Result<()> {
    claim_shape(input)?;
    card_revision(conn, &input.card_id, input.subject.card_revision)?;
    let binding = super::binding_by_digest(conn, &input.card_id, &input.subject.binding_digest)?
        .ok_or_else(|| blocked("Assurance source binding missing"))?;
    if binding.binding_digest != input.subject.binding_digest {
        return Err(blocked("Assurance source binding changed"));
    }
    let valid:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cards c JOIN workflow_board_approvals a ON a.card_id=c.card_id WHERE c.card_id=?1 AND a.id=?2 AND a.gate='plan' AND a.status='valid' AND c.plan_digest=?3 AND a.artifact_digest=?3 AND a.plan_digest=?3 AND a.spec_digest IS c.spec_digest AND a.tasks_digest IS c.tasks_digest)",params![input.card_id,input.subject.plan_approval_id,input.subject.native_plan_digest],|r|r.get(0)).map_err(sql)?;
    if !valid {
        return Err(blocked(
            "Assurance requires its exact current native Plan approval",
        ));
    }
    Ok(())
}
pub(super) fn outcome(outcome: &Outcome) -> Result<()> {
    legion_contracts::workflow_board::validate_whole_file_knowledge_observations(
        &outcome.knowledge_inputs,
    )
    .map_err(|message| blocked(&message))?;
    if outcome.note.trim().is_empty()
        || outcome.note.len() > 4096
        || outcome.evidence_digest.as_deref().is_some_and(|v| !hash(v))
        || (outcome.result != Verdict::Unavailable && outcome.evidence_digest.is_none())
    {
        return Err(blocked(
            "Assurance outcome requires bounded exact native evidence",
        ));
    }
    Ok(())
}
