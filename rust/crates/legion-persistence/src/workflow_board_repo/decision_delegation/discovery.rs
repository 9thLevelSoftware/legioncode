use legion_contracts::workflow_board::{
    WorkflowDecisionDelegation, WorkflowDecisionDelegationEntry,
    WorkflowDecisionDelegationStatus as Status, WorkflowDecisionDelegations,
    WorkflowDecisionDelegationsInput, WorkflowDecisionEligibleSession,
    WorkflowDelegatedDecisionInput,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{
    DecisionPrincipal, DelegatedDecision, Error, Result, authorize, denied, load, require_human,
    sql,
};

const SESSION_LIMIT: usize = 16;
const GRANT_LIMIT: usize = 32;

pub fn list(
    conn: &Connection,
    input: &WorkflowDecisionDelegationsInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<WorkflowDecisionDelegations> {
    let tx = conn.unchecked_transaction().map_err(sql)?;
    let result = read(&tx, input, actor, now)?;
    tx.commit().map_err(sql)?;
    Ok(result)
}

fn read(
    conn: &Connection,
    input: &WorkflowDecisionDelegationsInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<WorkflowDecisionDelegations> {
    require_human(conn, actor, now)?;
    let (card_revision, thread_id, run_active): (u64, Option<String>, bool) = conn
        .query_row(
            "SELECT card.revision, run.thread_id,
                    card.stage = 'spec' AND card.status IN ('active','blocked') AND run.status = 'running'
             FROM workflow_board_stage_runs run
             JOIN workflow_board_cards card ON card.card_id = run.card_id
             JOIN projection_projects project ON project.project_id = card.project_id
             WHERE card.card_id = ?1 AND run.id = ?2 AND run.stage = 'spec'
             AND card.archived_at IS NULL AND project.deleted_at IS NULL",
            params![input.card_id.as_str(), input.stage_run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(sql)?
        .ok_or_else(|| denied("The Spec stage run is unavailable for this card."))?;
    let active_thread = thread_id
        .as_deref()
        .filter(|thread| run_active && !thread.is_empty());
    let mut eligible_sessions = active_thread
        .map(|thread| sessions(conn, thread, now))
        .transpose()?
        .unwrap_or_default();
    let mut grants = grants(conn, input, actor, card_revision, active_thread, now)?;
    let sessions_truncated = eligible_sessions.len() > SESSION_LIMIT;
    let grants_truncated = grants.len() > GRANT_LIMIT;
    eligible_sessions.truncate(SESSION_LIMIT);
    grants.truncate(GRANT_LIMIT);
    Ok(WorkflowDecisionDelegations {
        card_id: input.card_id.clone(),
        stage_run_id: input.stage_run_id.clone(),
        thread_id,
        card_revision,
        eligible_sessions,
        sessions_truncated,
        grants,
        grants_truncated,
    })
}

fn sessions(
    conn: &Connection,
    thread: &str,
    now: &str,
) -> Result<Vec<WorkflowDecisionEligibleSession>> {
    let mut statement = conn
        .prepare_cached(
            "SELECT session_id, client_label
         FROM auth_sessions
         WHERE subject = ?1 AND revoked_at IS NULL AND julianday(expires_at) > julianday(?2)
         ORDER BY issued_at DESC, session_id LIMIT ?3",
        )
        .map_err(sql)?;
    let rows = statement
        .query_map(
            params![format!("thread:{thread}"), now, SESSION_LIMIT + 1],
            |row| {
                Ok(WorkflowDecisionEligibleSession {
                    session_id: row.get(0)?,
                    label: row.get(1)?,
                })
            },
        )
        .map_err(sql)?;
    rows.collect::<rusqlite::Result<_>>().map_err(sql)
}

fn grants(
    conn: &Connection,
    input: &WorkflowDecisionDelegationsInput,
    actor: DecisionPrincipal<'_>,
    revision: u64,
    active_thread: Option<&str>,
    now: &str,
) -> Result<Vec<WorkflowDecisionDelegationEntry>> {
    let mut statement = conn
        .prepare_cached(
            "SELECT grant_id, grant_version FROM workflow_board_decision_delegations
         WHERE card_id = ?1 AND stage_run_id = ?2 AND granted_by = ?3 AND grantor_session_id = ?4
         ORDER BY granted_at DESC, grant_id DESC LIMIT ?5",
        )
        .map_err(sql)?;
    let ids = statement
        .query_map(
            params![
                input.card_id.as_str(),
                input.stage_run_id,
                actor.subject,
                actor.session,
                GRANT_LIMIT + 1
            ],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?)),
        )
        .map_err(sql)?;
    ids.map(|result| {
        let (id, version) = result.map_err(sql)?;
        let grant = load(conn, &input.card_id, &id, version)?;
        let status = classify(conn, &grant, revision, active_thread, now)?;
        Ok(WorkflowDecisionDelegationEntry { grant, status })
    })
    .collect()
}

fn classify(
    conn: &Connection,
    grant: &WorkflowDecisionDelegation,
    revision: u64,
    active_thread: Option<&str>,
    now: &str,
) -> Result<Status> {
    if grant.consumed_at.is_some() {
        return Ok(Status::Used);
    }
    if grant.revoked_at.is_some() {
        return Ok(Status::Revoked);
    }
    let Some(thread_id) = active_thread else {
        return Ok(Status::Inactive);
    };
    let request = WorkflowDelegatedDecisionInput {
        grant_id: grant.grant_id.clone(),
        grant_version: grant.grant_version,
    };
    let use_grant = DelegatedDecision {
        request: &request,
        agent: DecisionPrincipal {
            subject: &grant.grantee_subject,
            session: &grant.grantee_session_id,
        },
        stage_run_id: &grant.stage_run_id,
        thread_id,
    };
    match authorize(conn, &grant.card_id, revision, use_grant, now) {
        Ok(_) => Ok(Status::Pending),
        Err(Error::PreconditionFailed(_)) => Ok(Status::Inactive),
        Err(error) => Err(error),
    }
}
