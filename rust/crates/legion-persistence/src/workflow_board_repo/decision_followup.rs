use legion_contracts::workflow_board::{
    WorkflowBoardRecordDecisionFollowupInput, WorkflowDecisionFollowupRecord,
    validate_decision_followup,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::cards::load_card_row;
use super::decision_delegation::{DecisionPrincipal, require_human};
use super::invalidation::{RevisionWrite, insert_revision_ledger_with_actor};
use super::{WorkflowBoardRepoError as Error, WriteTx};

fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "record_decision_followup",
        source,
    }
}

pub fn preflight(
    conn: &Connection,
    input: &WorkflowBoardRecordDecisionFollowupInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<(), Error> {
    require_human(conn, actor, now)?;
    if let Some(content) = &input.followup {
        validate_decision_followup(content).map_err(Error::InvalidInput)?;
    }
    let actual:Option<(i64,String)>=conn.query_row("SELECT c.revision,d.status FROM workflow_board_cards c JOIN workflow_board_decisions d ON d.card_id=c.card_id JOIN projection_projects p ON p.project_id=c.project_id WHERE c.card_id=?1 AND d.decision_id=?2 AND c.archived_at IS NULL AND p.deleted_at IS NULL AND c.status NOT IN ('completed','shipped')",params![input.card_id.as_str(),input.decision_id],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    let Some((revision, status)) = actual else {
        return Err(Error::PreconditionFailed(
            "The unresolved decision is unavailable for follow-up.".into(),
        ));
    };
    if u64::try_from(revision).ok() != Some(input.expected_revision) {
        return Err(Error::RevisionConflict {
            card_id: input.card_id.to_string(),
            expected_revision: i64::try_from(input.expected_revision).unwrap_or(i64::MAX),
            actual_revision: revision,
        });
    }
    if status != "unresolved" {
        return Err(Error::PreconditionFailed(
            "Follow-up can only be recorded for an unresolved decision.".into(),
        ));
    }
    Ok(())
}

pub fn record(
    conn: &Connection,
    input: &WorkflowBoardRecordDecisionFollowupInput,
    actor: DecisionPrincipal<'_>,
    revision_id: &str,
    now: &str,
) -> Result<(), Error> {
    let tx = WriteTx::begin(conn)?;
    preflight(conn, input, actor, now)?;
    let card = load_card_row(conn, input.card_id.as_str())?;
    let previous: Option<String> = conn.query_row("SELECT followup_json FROM workflow_board_decisions WHERE card_id=?1 AND decision_id=?2",params![input.card_id.as_str(),input.decision_id],|row|row.get(0)).map_err(sql)?;
    let next_revision = card
        .revision
        .checked_add(1)
        .ok_or_else(|| Error::InvalidInput("Card revision limit reached".to_owned()))?;
    let record = input
        .followup
        .clone()
        .map(|content| WorkflowDecisionFollowupRecord {
            content,
            recorded_by: actor.subject.to_owned(),
            recorded_by_session: actor.session.to_owned(),
            recorded_at: now.to_owned(),
            card_revision: input.expected_revision + 1,
        });
    let json = record
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|source| Error::Json {
            operation: "serialize_decision_followup",
            source,
        })?;
    conn.execute("UPDATE workflow_board_decisions SET followup_json=?3,updated_at=?4 WHERE card_id=?1 AND decision_id=?2 AND status='unresolved'",params![input.card_id.as_str(),input.decision_id,json,now]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET revision=?2,updated_at=?3 WHERE card_id=?1",
        params![input.card_id.as_str(), next_revision, now],
    )
    .map_err(sql)?;
    let payload = serde_json::json!({ "decisionId":input.decision_id,"previous":previous.map(|value|serde_json::from_str::<serde_json::Value>(&value)).transpose().map_err(|source|Error::Json { operation:"parse_previous_followup",source })?,"followup":record,"recordedBy":actor.subject,"recordedBySession":actor.session });
    insert_revision_ledger_with_actor(
        conn,
        &RevisionWrite {
            revision_id,
            card_id: input.card_id.as_str(),
            revision: next_revision,
            stage: &card.stage,
            kind: "exploration_step",
            summary: "Recorded unresolved decision follow-up",
            spec_digest: card.spec_digest.as_deref(),
            plan_digest: card.plan_digest.as_deref(),
            payload_json: &payload.to_string(),
            now,
        },
        "client",
    )?;
    tx.commit()
}
