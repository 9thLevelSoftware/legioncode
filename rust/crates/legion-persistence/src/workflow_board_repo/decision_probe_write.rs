use super::super::{
    WriteTx,
    invalidation::{RevisionWrite, insert_revision_ledger_with_actor},
};
use super::{
    Connection, DecisionPrincipal, Error, Input, Receipt, Result, blocked, hash, json, preflight,
    read, require_authority, sql,
};
use legion_contracts::workflow_board::WorkflowBoardIntakeSourceAssessment;
#[derive(Clone, Copy)]
pub struct CommitContext<'a> {
    pub input: &'a Input,
    pub actor: DecisionPrincipal<'a>,
    pub revision_id: &'a str,
    pub now: &'a str,
    pub expected_root_binding: &'a str,
}
pub fn commit(
    conn: &Connection,
    context: CommitContext<'_>,
    assessment: WorkflowBoardIntakeSourceAssessment,
    mut verify: impl FnMut(u64) -> Result<()>,
) -> Result<Receipt> {
    let CommitContext {
        input,
        actor,
        revision_id,
        now,
        expected_root_binding,
    } = context;
    let tx = WriteTx::begin(conn)?;
    let current = preflight(conn, input, actor, now)?;
    verify(input.expected_revision)?;
    if current.root_binding != expected_root_binding {
        return Err(Error::RevisionConflict {
            card_id: input.card_id.to_string(),
            expected_revision: i64::try_from(input.expected_revision).unwrap_or(i64::MAX),
            actual_revision: i64::try_from(current.revision).unwrap_or(i64::MAX),
        });
    }
    if assessment.project_id != input.project_id
        || assessment.card_id != input.card_id
        || assessment.revision != input.expected_revision
        || assessment.spec_digest != current.spec_digest
        || assessment.sources.is_empty()
    {
        return Err(blocked(
            "Probe measurement no longer matches the exact captured subject",
        ));
    }
    let revision = input
        .expected_revision
        .checked_add(1)
        .ok_or_else(|| blocked("Probe revision overflow"))?;
    let mut receipt = Receipt {
        schema_version: 1,
        input: input.clone(),
        investigation: current
            .investigation
            .ok_or_else(|| blocked("Investigation missing"))?,
        assessment,
        revision,
        measured_by: actor.subject.into(),
        measured_at: now.into(),
        receipt_digest: String::new(),
    };
    receipt.receipt_digest = hash(&receipt)?;
    let raw = json(&receipt)?;
    read(&raw)?;
    conn.execute("INSERT INTO workflow_board_decision_probe_receipts(project_id,command_id,card_id,decision_id,actor_session,request_digest,root_binding,receipt_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",rusqlite::params![input.project_id.as_str(),input.command_id,input.card_id.as_str(),input.decision_id,actor.session,hash(input)?,current.root_binding,raw]).map_err(sql)?;
    let changed=conn.execute("UPDATE workflow_board_cards SET revision=?3,updated_at=?4 WHERE card_id=?1 AND revision=?2",rusqlite::params![input.card_id.as_str(),input.expected_revision,revision,now]).map_err(sql)?;
    if changed != 1 {
        return Err(blocked("Probe revision changed before receipt commit"));
    }
    let card = super::super::cards::load_card_row(conn, input.card_id.as_str())?;
    insert_revision_ledger_with_actor(
        conn,
        &RevisionWrite {
            revision_id,
            card_id: input.card_id.as_str(),
            revision: i64::try_from(revision).map_err(|_| blocked("Revision overflow"))?,
            stage: &card.stage,
            kind: "exploration_step",
            summary: "Recorded bounded intake source investigation probe",
            spec_digest: card.spec_digest.as_deref(),
            plan_digest: card.plan_digest.as_deref(),
            payload_json: &json(&serde_json::json!({"decisionInvestigationProbe":receipt}))?,
            now,
        },
        "client",
    )?;
    verify(revision)?;
    require_authority(conn, actor, now)?;
    tx.commit()?;
    Ok(receipt)
}
