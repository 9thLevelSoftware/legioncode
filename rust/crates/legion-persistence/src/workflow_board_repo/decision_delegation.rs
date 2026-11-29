use legion_contracts::{
    ids::WorkflowCardId,
    permissions::{RpcCallerKind, caller_kind_from_subject},
    workflow_board::{
        WorkflowDecisionDelegation, WorkflowDecisionDelegationAction,
        WorkflowDelegatedDecisionInput,
    },
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{WorkflowBoardRepoError as Error, WriteTx};

mod discovery;
pub use discovery::list;

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
pub struct DecisionPrincipal<'a> {
    pub subject: &'a str,
    pub session: &'a str,
}

#[derive(Clone, Copy)]
pub struct DelegatedDecision<'a> {
    pub request: &'a WorkflowDelegatedDecisionInput,
    pub agent: DecisionPrincipal<'a>,
    pub stage_run_id: &'a str,
    pub thread_id: &'a str,
}

fn denied(message: &str) -> Error {
    Error::PreconditionFailed(message.to_owned())
}

fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "decision_delegation",
        source,
    }
}

fn active_subject(conn: &Connection, session: &str, now: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT subject FROM auth_sessions WHERE session_id = ?1 AND revoked_at IS NULL
         AND julianday(expires_at) > julianday(?2)",
        params![session, now],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql)
}

pub(crate) fn require_human(
    conn: &Connection,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<()> {
    if caller_kind_from_subject(actor.subject) != RpcCallerKind::Client
        || active_subject(conn, actor.session, now)?.as_deref() != Some(actor.subject)
    {
        return Err(denied(
            "Decision delegation requires an authenticated human session.",
        ));
    }
    Ok(())
}

fn validate_spec_run(
    conn: &Connection,
    card: &str,
    stage_run: &str,
    revision: u64,
) -> Result<String> {
    conn.query_row(
        "SELECT run.thread_id FROM workflow_board_stage_runs run
         JOIN workflow_board_cards card ON card.card_id = run.card_id
         JOIN projection_projects project ON project.project_id = card.project_id
         WHERE run.id = ?1 AND card.card_id = ?2 AND card.revision = ?3
         AND project.deleted_at IS NULL AND card.archived_at IS NULL
         AND card.stage = 'spec' AND card.status IN ('active','blocked')
         AND run.stage = 'spec' AND run.status = 'running' AND run.thread_id IS NOT NULL",
        params![stage_run, card, revision],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql)?
    .ok_or_else(|| denied("The exact Spec stage or card revision is no longer active."))
}

fn current_recommendation(conn: &Connection, card: &str, decision: &str) -> Result<String> {
    conn.query_row(
        "SELECT recommendation FROM workflow_board_decisions
         WHERE card_id = ?1 AND decision_id = ?2 AND status = 'unresolved'
         AND length(trim(recommendation)) > 0",
        params![card, decision],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql)?
    .ok_or_else(|| denied("No recommendation is available on this pending decision."))
}

fn agent_for_thread(subject: &str, thread: &str) -> bool {
    subject == "mcp-oauth" || subject.strip_prefix("thread:") == Some(thread)
}

fn load(
    conn: &Connection,
    card: &WorkflowCardId,
    grant: &str,
    version: u64,
) -> Result<WorkflowDecisionDelegation> {
    conn.query_row(
        "SELECT decision_id, card_revision, frozen_answer, granted_by, grantor_session_id,
                grantee_subject, grantee_session_id, stage_run_id, thread_id, granted_at, expires_at,
                revoked_at, consumed_at
         FROM workflow_board_decision_delegations
         WHERE card_id = ?1 AND grant_id = ?2 AND grant_version = ?3",
        params![card.as_str(), grant, version],
        |row| {
            Ok(WorkflowDecisionDelegation {
                grant_id: grant.to_owned(),
                grant_version: version,
                card_id: card.clone(),
                decision_id: row.get(0)?,
                card_revision: row.get(1)?,
                frozen_answer: row.get(2)?,
                granted_by: row.get(3)?,
                grantor_session_id: row.get(4)?,
                grantee_subject: row.get(5)?,
                grantee_session_id: row.get(6)?,
                stage_run_id: row.get(7)?,
                thread_id: row.get(8)?,
                granted_at: row.get(9)?,
                expires_at: row.get(10)?,
                revoked_at: row.get(11)?,
                consumed_at: row.get(12)?,
            })
        },
    )
    .optional()
    .map_err(sql)?
    .ok_or_else(|| denied("Decision delegation is unavailable for this card and grant version."))
}

fn expiry_valid(conn: &Connection, expiry: Option<&str>, now: &str) -> Result<bool> {
    conn.query_row(
        "SELECT ?1 IS NULL OR coalesce(julianday(?1) > julianday(?2), 0)",
        params![expiry, now],
        |row| row.get(0),
    )
    .map_err(sql)
}

pub fn manage(
    conn: &Connection,
    action: &WorkflowDecisionDelegationAction,
    actor: DecisionPrincipal<'_>,
    new_id: &str,
    now: &str,
) -> Result<WorkflowDecisionDelegation> {
    let tx = WriteTx::begin(conn)?;
    require_human(conn, actor, now)?;
    let grant = match action {
        WorkflowDecisionDelegationAction::Grant {
            card_id,
            decision_id,
            expected_revision,
            expected_recommendation,
            stage_run_id,
            grantee_session_id,
            expires_at,
        } => {
            let thread =
                validate_spec_run(conn, card_id.as_str(), stage_run_id, *expected_revision)?;
            let grantee = active_subject(conn, grantee_session_id, now)?
                .filter(|subject| agent_for_thread(subject, &thread))
                .ok_or_else(|| {
                    denied("Select an authenticated agent session for this Spec run.")
                })?;
            let answer = current_recommendation(conn, card_id.as_str(), decision_id)?;
            if answer != *expected_recommendation
                || answer.trim() != answer
                || !expiry_valid(conn, expires_at.as_deref(), now)?
            {
                return Err(denied(
                    "The displayed recommendation changed or the expiry is invalid.",
                ));
            }
            conn.execute(
                "INSERT INTO workflow_board_decision_delegations
                 (grant_id, card_id, decision_id, card_revision, frozen_answer, granted_by,
                  grantor_session_id, grantee_subject, grantee_session_id, stage_run_id, thread_id,
                  granted_at, expires_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![
                    new_id,
                    card_id.as_str(),
                    decision_id,
                    expected_revision,
                    answer,
                    actor.subject,
                    actor.session,
                    grantee,
                    grantee_session_id,
                    stage_run_id,
                    thread,
                    now,
                    expires_at
                ],
            )
            .map_err(sql)?;
            load(conn, card_id, new_id, 1)?
        }
        WorkflowDecisionDelegationAction::Revoke {
            card_id,
            grant_id,
            grant_version,
        } => {
            let grant = load(conn, card_id, grant_id, *grant_version)?;
            if grant.granted_by != actor.subject
                || grant.grantor_session_id != actor.session
                || grant.consumed_at.is_some()
            {
                return Err(denied(
                    "Only the grantor can revoke an unconsumed delegation.",
                ));
            }
            conn.execute(
                "UPDATE workflow_board_decision_delegations SET revoked_at = ?2, revoked_by_session_id = ?3
                 WHERE grant_id = ?1 AND revoked_at IS NULL AND consumed_at IS NULL",
                params![grant_id, now, actor.session],
            ).map_err(sql)?;
            load(conn, card_id, grant_id, *grant_version)?
        }
    };
    tx.commit()?;
    Ok(grant)
}

pub fn authorize(
    conn: &Connection,
    card: &WorkflowCardId,
    revision: u64,
    delegation: DelegatedDecision<'_>,
    now: &str,
) -> Result<WorkflowDecisionDelegation> {
    let grant = load(
        conn,
        card,
        &delegation.request.grant_id,
        delegation.request.grant_version,
    )?;
    if grant.card_revision != revision
        || grant.stage_run_id != delegation.stage_run_id
        || grant.thread_id != delegation.thread_id
        || grant.grantee_subject != delegation.agent.subject
        || grant.grantee_session_id != delegation.agent.session
        || grant.revoked_at.is_some()
        || grant.consumed_at.is_some()
        || !expiry_valid(conn, grant.expires_at.as_deref(), now)?
        || !agent_for_thread(delegation.agent.subject, delegation.thread_id)
        || active_subject(conn, delegation.agent.session, now)?.as_deref()
            != Some(delegation.agent.subject)
        || active_subject(conn, &grant.grantor_session_id, now)?.as_deref()
            != Some(grant.granted_by.as_str())
        || validate_spec_run(conn, card.as_str(), &grant.stage_run_id, revision)?
            != delegation.thread_id
        || current_recommendation(conn, card.as_str(), &grant.decision_id)? != grant.frozen_answer
    {
        return Err(denied(
            "Decision delegation no longer authorizes this agent, decision, or revision.",
        ));
    }
    Ok(grant)
}

/// Run within the same write transaction as the resulting Explore action.
pub fn consume(
    conn: &Connection,
    card: &WorkflowCardId,
    revision: u64,
    delegation: DelegatedDecision<'_>,
    now: &str,
) -> Result<()> {
    if conn.is_autocommit() {
        return Err(denied(
            "Decision delegation must settle with the exploration transaction.",
        ));
    }
    let grant = authorize(conn, card, revision, delegation, now)?;
    conn.execute(
        "UPDATE workflow_board_decision_delegations SET consumed_at = ?2, consumed_by_session_id = ?3
         WHERE grant_id = ?1",
        params![grant.grant_id, now, delegation.agent.session],
    ).map_err(sql)?;
    Ok(())
}
