//! Process-local transport credentials for an already bound native Spec run.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use legion_persistence::ownership::format_epoch_millis_utc;
use legion_providers::acp::protocol::{HttpHeaderEntry, McpServerSpec};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

const PURPOSE: &str = "managed-spec-mcp";
const PREFIX: &str = "legion-managed-spec-v1.";
const LEASE_MILLIS: i64 = 15 * 60 * 1000;
const LEASE_LIMIT: usize = 128;

pub struct ManagedSpecMcp {
    endpoint: String,
    leases: Mutex<HashMap<String, ManagedSpecMcpLease>>,
    pub(crate) drafts: crate::native_stage_draft::NativeStageDraftMcp,
}

#[derive(Clone)]
pub(crate) struct ManagedSpecMcpLease {
    pub(crate) endpoint: String,
    pub(crate) bearer: String,
    pub(crate) bearer_hash: [u8; 32],
    pub(crate) identity: ManagedSpecMcpIdentity,
    pub(crate) expires_at_ms: i64,
}

#[derive(Clone)]
pub struct ManagedSpecMcpIdentity {
    pub session_id: String,
    pub subject: String,
    pub stage_run_id: String,
    pub thread_id: String,
}

impl ManagedSpecMcp {
    pub(crate) fn retire(
        &self,
        conn: &Connection,
        lease: &ManagedSpecMcpLease,
    ) -> rusqlite::Result<()> {
        if crate::native_stage_draft::NativeStageDraftMcp::is_draft_bearer(&lease.bearer) {
            return self.drafts.retire(conn, lease);
        }
        if let Ok(mut leases) = self.leases.lock()
            && leases
                .get(&lease.identity.thread_id)
                .is_some_and(|current| current.bearer_hash == lease.bearer_hash)
        {
            leases.remove(&lease.identity.thread_id);
        }
        conn.execute(
            "UPDATE auth_sessions SET revoked_at=?2 WHERE session_id=?1 AND revoked_at IS NULL",
            params![lease.identity.session_id, format_epoch_millis_utc(now_ms())],
        )?;
        Ok(())
    }
    pub fn for_listener(address: SocketAddr) -> Option<Self> {
        address.ip().is_loopback().then(|| Self {
            endpoint: format!("http://{address}/mcp"),
            leases: Mutex::new(HashMap::new()),
            drafts: crate::native_stage_draft::NativeStageDraftMcp::default(),
        })
    }

    pub fn invalidate_previous_process(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute(
            "UPDATE auth_sessions SET revoked_at = ?1 WHERE method = ?2 AND revoked_at IS NULL",
            params![format_epoch_millis_utc(now_ms()), PURPOSE],
        )?;
        Ok(())
    }

    pub fn is_managed_bearer(bearer: &str) -> bool {
        bearer.starts_with(PREFIX)
    }

    pub fn draft_authority(
        &self,
        conn: &Connection,
        bearer: &str,
    ) -> rusqlite::Result<Option<crate::native_stage_draft::NativeStageDraftAuthority>> {
        self.drafts.authenticate(conn, bearer)
    }

    pub fn chat_authority(
        &self,
        conn: &Connection,
        bearer: &str,
    ) -> rusqlite::Result<Option<crate::native_stage_draft::ChatFeatureAuthority>> {
        self.drafts.authenticate_chat(conn, bearer)
    }

    /// The feature tools' record of who sent each chat message.
    pub fn chat_messages(&self) -> &crate::native_stage_draft::NativeStageDraftMcp {
        &self.drafts
    }

    /// The bearer a Codex turn would get. Lets server tests call the tools without a process.
    #[doc(hidden)]
    pub fn turn_bearer_for_tests(
        &self,
        conn: &Connection,
        thread: &str,
        message: &str,
    ) -> rusqlite::Result<Option<String>> {
        Ok(self
            .lease_for_codex_thread(conn, thread, message)?
            .map(|lease| lease.bearer))
    }

    /// Ends the turn [`Self::turn_bearer_for_tests`] stood in for.
    #[doc(hidden)]
    pub fn end_turn_for_tests(&self, conn: &Connection, thread: &str) -> rusqlite::Result<()> {
        match self.drafts.turn_lease(thread) {
            Some(lease) => self.retire(conn, &lease),
            None => Ok(()),
        }
    }

    pub(crate) fn lease_for_codex_thread(
        &self,
        conn: &Connection,
        thread: &str,
        message: &str,
    ) -> rusqlite::Result<Option<ManagedSpecMcpLease>> {
        if let Some(lease) = self.drafts.lease(conn, thread, &self.endpoint)? {
            return Ok(Some(lease));
        }
        if let Some(lease) = self
            .drafts
            .lease_chat(conn, thread, message, &self.endpoint)?
        {
            return Ok(Some(lease));
        }
        self.lease_for_thread(conn, thread)
    }

    pub fn authenticate(
        &self,
        conn: &Connection,
        bearer: &str,
    ) -> rusqlite::Result<Option<ManagedSpecMcpIdentity>> {
        let hash: [u8; 32] = Sha256::digest(bearer.as_bytes()).into();
        let now = now_ms();
        let Ok(leases) = self.leases.lock() else {
            return Ok(None);
        };
        for lease in leases.values() {
            if lease.bearer_hash == hash && live(conn, lease, now)? {
                return Ok(Some(lease.identity.clone()));
            }
        }
        Ok(None)
    }

    pub(crate) fn lease_for_thread(
        &self,
        conn: &Connection,
        thread: &str,
    ) -> rusqlite::Result<Option<ManagedSpecMcpLease>> {
        let Some(stage_run_id) = running_spec(conn, thread)? else {
            return Ok(None);
        };
        let now = now_ms();
        let Ok(mut leases) = self.leases.lock() else {
            return Ok(None);
        };
        leases.retain(|_, lease| lease.expires_at_ms > now);
        if let Some(lease) = leases.get(thread) {
            if lease.identity.stage_run_id == stage_run_id && live(conn, lease, now)? {
                return Ok(Some(lease.clone()));
            }
            conn.execute(
                "UPDATE auth_sessions SET revoked_at = ?2 WHERE session_id = ?1 AND revoked_at IS NULL",
                params![lease.identity.session_id, format_epoch_millis_utc(now)],
            )?;
            leases.remove(thread);
        }
        if leases.len() >= LEASE_LIMIT {
            return Ok(None);
        }
        let identity = ManagedSpecMcpIdentity {
            session_id: uuid::Uuid::new_v4().to_string(),
            subject: format!("thread:{thread}"),
            stage_run_id,
            thread_id: thread.to_owned(),
        };
        let bearer = format!("{PREFIX}{}", uuid::Uuid::new_v4().simple());
        let lease = ManagedSpecMcpLease {
            endpoint: self.endpoint.clone(),
            bearer_hash: Sha256::digest(bearer.as_bytes()).into(),
            bearer,
            identity,
            expires_at_ms: now + LEASE_MILLIS,
        };
        // Standard bearer auth cannot authenticate a managed session, even when its row remains.
        conn.execute(
            "INSERT INTO auth_sessions (session_id, subject, scopes, method, client_label, issued_at, expires_at)
             VALUES (?1, ?2, '[]', ?3, 'Managed Spec agent', ?4, ?5)",
            params![
                lease.identity.session_id,
                lease.identity.subject,
                PURPOSE,
                format_epoch_millis_utc(now),
                format_epoch_millis_utc(lease.expires_at_ms),
            ],
        )?;
        leases.insert(thread.to_owned(), lease.clone());
        Ok(Some(lease))
    }
}

impl ManagedSpecMcpLease {
    pub(crate) fn codex_credentials(&self) -> (&str, &str) {
        (&self.endpoint, &self.bearer)
    }
    pub(crate) fn server(&self) -> McpServerSpec {
        McpServerSpec::Http {
            name: "legion-managed-spec".to_owned(),
            url: self.endpoint.clone(),
            headers: vec![HttpHeaderEntry {
                name: "Authorization".to_owned(),
                value: format!("Bearer {}", self.bearer),
            }],
        }
    }

    pub(crate) fn redact(&self, text: &str) -> String {
        text.replace(&self.bearer, "[redacted]")
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(i64::MAX - LEASE_MILLIS)
}

fn running_spec(conn: &Connection, thread: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT run.id FROM workflow_board_stage_runs run
         JOIN workflow_board_cards card ON card.card_id = run.card_id
         JOIN projection_projects project ON project.project_id = card.project_id
         WHERE run.thread_id = ?1 AND run.stage = 'spec' AND run.status = 'running'
           AND card.stage = 'spec' AND card.status IN ('active','blocked')
           AND card.archived_at IS NULL AND project.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM workflow_board_chat_links link
             WHERE link.card_id = card.card_id AND link.unlinked_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM workflow_board_stage_runs next
             WHERE next.card_id = run.card_id AND next.stage = 'spec' AND next.attempt > run.attempt)
         ORDER BY run.created_at DESC, run.id LIMIT 1",
        [thread],
        |row| row.get(0),
    )
    .optional()
}

fn live(conn: &Connection, lease: &ManagedSpecMcpLease, now: i64) -> rusqlite::Result<bool> {
    if lease.expires_at_ms <= now
        || running_spec(conn, &lease.identity.thread_id)?.as_deref()
            != Some(&lease.identity.stage_run_id)
    {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM auth_sessions WHERE session_id = ?1 AND subject = ?2
          AND method = ?3 AND revoked_at IS NULL AND julianday(expires_at) > julianday(?4))",
        params![
            lease.identity.session_id,
            lease.identity.subject,
            PURPOSE,
            format_epoch_millis_utc(now),
        ],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests {
    use legion_contracts::{
        ids::WorkflowCardId,
        workflow_board::{
            WorkflowDecisionDelegationAction, WorkflowDecisionDelegationsInput,
            WorkflowDelegatedDecisionInput,
        },
    };
    use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session};
    use legion_persistence::pairing_tokens::verify_bearer_session_with_conn;
    use legion_persistence::sqlite::SqliteStore;
    use legion_persistence::workflow_board_repo::decision_delegation::{
        DecisionPrincipal, DelegatedDecision, consume, list, manage,
    };

    use super::*;

    #[test]
    fn managed_spec_lease_requires_persisted_run_and_is_process_local()
    -> Result<(), Box<dyn std::error::Error>> {
        let store = SqliteStore::open_in_memory()?;
        let conn = store.connection();
        let listener = "127.0.0.1:34567".parse()?;
        let broker = ManagedSpecMcp::for_listener(listener).ok_or("loopback broker")?;
        assert!(ManagedSpecMcp::for_listener("0.0.0.0:34567".parse()?).is_none());
        assert!(broker.lease_for_thread(conn, "thread")?.is_none());
        conn.execute_batch(
            "INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at)
             VALUES('project','Project','root','[]','now','now');
             INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at)
             VALUES('card','project','Card','spec','active','now','now');
             INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,
                card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
             VALUES('run','card','spec',1,'launch','running',1,'provider','model','full-access','default','{}','thread','now','now');",
        )?;
        let lease = broker
            .lease_for_thread(conn, "thread")?
            .ok_or("persisted active Spec run")?;
        let reused = broker
            .lease_for_thread(conn, "thread")?
            .ok_or("reused Spec lease")?;
        assert_eq!(lease.identity.session_id, reused.identity.session_id);
        let verified = broker
            .authenticate(conn, &lease.bearer)?
            .ok_or("live managed token")?;
        assert_eq!(verified.stage_run_id, "run");
        consume_through_grant(conn, &verified)?;
        assert!(verify_bearer_session_with_conn(conn, &lease.bearer, now_ms()).is_err());
        assert!(broker.authenticate(conn, "not-the-lease")?.is_none());
        let persisted: (String, String, Option<String>) = conn.query_row(
            "SELECT method,scopes,bearer_token_hash FROM auth_sessions WHERE session_id=?1",
            [&lease.identity.session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(persisted, (PURPOSE.to_owned(), "[]".to_owned(), None));
        let McpServerSpec::Http { url, headers, .. } = lease.server() else {
            return Err("managed Spec must use HTTP MCP".into());
        };
        assert_eq!(url, "http://127.0.0.1:34567/mcp");
        assert_eq!(headers[0].name, "Authorization");
        assert_eq!(lease.redact(&headers[0].value), "Bearer [redacted]");
        let restarted = ManagedSpecMcp::for_listener(listener).ok_or("restarted broker")?;
        assert!(restarted.authenticate(conn, &lease.bearer)?.is_none());
        ManagedSpecMcp::invalidate_previous_process(conn)?;
        assert!(broker.authenticate(conn, &lease.bearer)?.is_none());
        let renewed = restarted
            .lease_for_thread(conn, "thread")?
            .ok_or("new authorization")?;
        conn.execute(
            "UPDATE workflow_board_stage_runs SET status='completed' WHERE id='run'",
            [],
        )?;
        assert!(restarted.authenticate(conn, &renewed.bearer)?.is_none());
        Ok(())
    }

    fn consume_through_grant(
        conn: &Connection,
        verified: &ManagedSpecMcpIdentity,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let owner = issue_scoped_session(conn, IssueSessionInput::default().with_subject("human"))?;
        let actor = DecisionPrincipal {
            subject: &owner.subject,
            session: &owner.session_id,
        };
        let card = WorkflowCardId::new("card")?;
        let now = crate::outbox_state::utc_now_iso();
        let discovery = list(
            conn,
            &WorkflowDecisionDelegationsInput {
                card_id: card.clone(),
                stage_run_id: verified.stage_run_id.clone(),
            },
            actor,
            &now,
        )?;
        assert_eq!(discovery.eligible_sessions.len(), 1);
        assert_eq!(
            discovery.eligible_sessions[0].session_id,
            verified.session_id
        );
        conn.execute(
            "INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,recommendation,status,created_at,updated_at)
             VALUES('card','question','Choose storage','SQLite','unresolved',?1,?1)", [&now],
        )?;
        let grant = manage(
            conn,
            &WorkflowDecisionDelegationAction::Grant {
                card_id: card.clone(),
                decision_id: "question".into(),
                expected_revision: discovery.card_revision,
                expected_recommendation: "SQLite".into(),
                stage_run_id: verified.stage_run_id.clone(),
                grantee_session_id: verified.session_id.clone(),
                expires_at: None,
            },
            actor,
            "grant",
            &now,
        )?;
        let request = WorkflowDelegatedDecisionInput {
            grant_id: grant.grant_id,
            grant_version: grant.grant_version,
        };
        let delegation = DelegatedDecision {
            request: &request,
            agent: DecisionPrincipal {
                subject: &verified.subject,
                session: &verified.session_id,
            },
            stage_run_id: &verified.stage_run_id,
            thread_id: &verified.thread_id,
        };
        let tx = conn.unchecked_transaction()?;
        consume(&tx, &card, discovery.card_revision, delegation, &now)?;
        tx.commit()?;
        Ok(())
    }
}
