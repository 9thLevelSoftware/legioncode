use super::{
    Connection, DecisionPrincipal, Permit, ProposeInput, Receipt, Result, SettleInput, Status,
    WriteTx, authority, blocked, decode, encode, hash, params, require_subject, sql, text,
};
use crate::workflow_board_repo::types_m2::{CardPlanningDetail, ExploreStepInput};
use legion_contracts::workflow_board::{
    WorkflowBoardExploreAction, WorkflowBoardExploreAnswerInput, WorkflowBoardExploreStepInput,
};
use rusqlite::OptionalExtension as _;

fn pending(conn: &Connection, input: &SettleInput) -> Result<Receipt> {
    for id in [
        &input.project_id,
        &input.card_id,
        &input.proposal_id,
        &input.command_id,
    ] {
        text(id, 128)?;
    }
    let raw:String=conn.query_row("SELECT receipt_json FROM workflow_board_decision_revision_proposals WHERE project_id=?1 AND card_id=?2 AND proposal_id=?3",params![input.project_id,input.card_id,input.proposal_id],|r|r.get(0)).optional().map_err(sql)?.ok_or_else(||blocked("Exact decision revision proposal is unavailable"))?;
    let receipt: Receipt = decode(&raw)?;
    if receipt.subject.proposal_digest != input.expected_proposal_digest {
        return Err(blocked("Decision revision proposal digest changed"));
    }
    Ok(receipt)
}

fn replay(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
    status: Status,
) -> Result<Option<Receipt>> {
    authority(conn, actor, now)?;
    let row:Option<(String,String,String)>=conn.query_row("SELECT actor_session,request_digest,receipt_json FROM workflow_board_decision_revision_settlements WHERE project_id=?1 AND command_id=?2",params![input.project_id,input.command_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql)?;
    if let Some((session, digest, raw)) = row {
        let receipt: Receipt = decode(&raw)?;
        if session != actor.session
            || receipt.settled_by.as_deref() != Some(actor.subject)
            || digest != hash(&(input, status))?
        {
            return Err(blocked(
                "Decision revision command identity was already used",
            ));
        }
        return Ok(Some(receipt));
    }
    Ok(None)
}

pub fn replay_acceptance(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Option<Receipt>> {
    replay(conn, input, actor, now, Status::Accepted)
}

fn unsettled(conn: &Connection, receipt: &Receipt) -> Result<()> {
    let settled:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_decision_revision_settlements WHERE project_id=?1 AND proposal_id=?2)",params![receipt.subject.project_id,receipt.proposal_id],|r|r.get(0)).map_err(sql)?;
    if settled {
        return Err(blocked(
            "Decision revision is already settled. Inspect its history.",
        ));
    }
    Ok(())
}

pub fn propose(
    conn: &Connection,
    input: &ProposeInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Receipt> {
    authority(conn, actor, now)?;
    text(&input.command_id, 128)?;
    let tx = WriteTx::begin(conn)?;
    let row:Option<(String,String,String)>=conn.query_row("SELECT actor_session,request_digest,receipt_json FROM workflow_board_decision_revision_proposals WHERE project_id=?1 AND proposal_id=?2",params![input.subject.project_id,input.command_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql)?;
    if let Some((session, digest, raw)) = row {
        let receipt: Receipt = decode(&raw)?;
        if session != actor.session
            || receipt.proposed_by != actor.subject
            || digest != hash(input)?
        {
            return Err(blocked(
                "Decision revision proposal command identity was already used",
            ));
        }
        return Ok(receipt);
    }
    require_subject(conn, &input.subject)?;
    let pending:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_decision_revision_proposals p WHERE p.project_id=?1 AND p.card_id=?2 AND p.decision_id=?3 AND NOT EXISTS(SELECT 1 FROM workflow_board_decision_revision_settlements s WHERE s.project_id=p.project_id AND s.proposal_id=p.proposal_id))",params![input.subject.project_id,input.subject.card_id,input.subject.decision_id],|r|r.get(0)).map_err(sql)?;
    if pending {
        return Err(blocked(
            "Withdraw the pending decision revision before proposing its replacement",
        ));
    }
    let receipt = Receipt {
        proposal_id: input.command_id.clone(),
        subject: input.subject.clone(),
        status: Status::Pending,
        proposed_by: actor.subject.into(),
        proposed_at: now.into(),
        settled_by: None,
        settled_at: None,
        accepted_revision: None,
    };
    conn.execute("INSERT INTO workflow_board_decision_revision_proposals(project_id,proposal_id,card_id,decision_id,actor_session,request_digest,receipt_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![input.subject.project_id,input.command_id,input.subject.card_id,input.subject.decision_id,actor.session,hash(input)?,encode(&receipt)?]).map_err(sql)?;
    authority(conn, actor, now)?;
    tx.commit()?;
    Ok(receipt)
}

fn settle(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    receipt: &Receipt,
    authority_now: &str,
) -> Result<()> {
    authority(conn, actor, authority_now)?;
    conn.execute("INSERT INTO workflow_board_decision_revision_settlements(project_id,command_id,proposal_id,actor_session,request_digest,receipt_json) VALUES(?1,?2,?3,?4,?5,?6)",params![input.project_id,input.command_id,input.proposal_id,actor.session,hash(&(input,receipt.status))?,encode(receipt)?]).map_err(sql)?;
    authority(conn, actor, authority_now)?;
    Ok(())
}

pub fn withdraw(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Receipt> {
    if let Some(receipt) = replay(conn, input, actor, now, Status::Withdrawn)? {
        return Ok(receipt);
    }
    let tx = WriteTx::begin(conn)?;
    let mut receipt = pending(conn, input)?;
    unsettled(conn, &receipt)?;
    receipt.status = Status::Withdrawn;
    receipt.settled_by = Some(actor.subject.into());
    receipt.settled_at = Some(now.into());
    settle(conn, input, actor, &receipt, now)?;
    tx.commit()?;
    Ok(receipt)
}

pub fn acceptance_input(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<WorkflowBoardExploreStepInput> {
    authority(conn, actor, now)?;
    let receipt = pending(conn, input)?;
    unsettled(conn, &receipt)?;
    require_subject(conn, &receipt.subject)?;
    Ok(WorkflowBoardExploreStepInput {
        card_id: legion_contracts::ids::WorkflowCardId::new(&input.card_id)
            .map_err(|_| blocked("Invalid decision card ID"))?,
        expected_revision: receipt.subject.expected_revision,
        action: None,
        continue_round: Some(true),
        answers: Some(vec![WorkflowBoardExploreAnswerInput {
            decision_id: receipt.subject.decision_id,
            action: Some(WorkflowBoardExploreAction::Edit),
            choice: None,
            answer: Some(receipt.subject.proposed_answer),
            note: Some(receipt.subject.reason),
        }]),
    })
}

pub fn accept_exploration(
    conn: &Connection,
    input: &SettleInput,
    actor: DecisionPrincipal<'_>,
    explore: &ExploreStepInput<'_>,
    now: &str,
    authority_now: &str,
) -> Result<CardPlanningDetail> {
    authority(conn, actor, authority_now)?;
    let tx = WriteTx::begin(conn)?;
    let mut receipt = pending(conn, input)?;
    unsettled(conn, &receipt)?;
    require_subject(conn, &receipt.subject)?;
    let answer = explore
        .answers
        .first()
        .ok_or_else(|| blocked("Decision revision answer missing"))?;
    if explore.action.is_some()
        || explore.continue_round != Some(true)
        || explore.card_id != input.card_id
        || u64::try_from(explore.expected_revision).ok() != Some(receipt.subject.expected_revision)
        || explore.answers.len() != 1
        || answer.decision_id != receipt.subject.decision_id
        || answer.action != "edit"
        || answer.answer != Some(receipt.subject.proposed_answer.as_str())
        || answer.rationale != Some(receipt.subject.reason.as_str())
    {
        return Err(blocked(
            "Decision revision exploration does not match its exact proposal",
        ));
    }
    let permit = Permit {
        card: input.card_id.clone(),
        decision: receipt.subject.decision_id.clone(),
        answer: receipt.subject.proposed_answer.clone(),
    };
    let detail = crate::workflow_board_repo::exploration::explore_step_reviewed(
        conn, explore, now, &permit,
    )?;
    receipt.status = Status::Accepted;
    receipt.settled_by = Some(actor.subject.into());
    receipt.settled_at = Some(now.into());
    receipt.accepted_revision = Some(
        u64::try_from(detail.card_detail.card.revision)
            .map_err(|_| blocked("Invalid accepted revision"))?,
    );
    settle(conn, input, actor, &receipt, authority_now)?;
    tx.commit()?;
    Ok(detail)
}
