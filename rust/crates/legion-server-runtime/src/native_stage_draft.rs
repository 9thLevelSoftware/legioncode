//! Process-local draft authority, distinct from decision delegation and approval.
use crate::managed_spec_mcp::ManagedSpecMcpLease;
use legion_contracts::workflow_board::{
    WorkflowBoardStageDraftAuthorization as View,
    WorkflowBoardStageDraftAuthorizationInput as Input,
    WorkflowBoardStageDraftAuthorizationStatus as Status, WorkflowBoardStageDraftStage as Stage,
};
use legion_persistence::ownership::format_epoch_millis_utc;
use rusqlite::{Connection, params};
use std::{collections::HashMap, sync::Mutex};

mod chat;
#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod tests;
mod validation;
pub use chat::ChatFeatureAuthority;
pub(crate) use chat::{agent_writes_allowed, draftable_stage, ordinary_chat_project};
use validation::{denied, require_human, require_scope};
const PREFIX: &str = "legion-native-stage-draft-v1.";
const PURPOSE: &str = "native-stage-draft-mcp";
const LIFETIME: i64 = 15 * 60 * 1000;

#[derive(Clone)]
pub struct NativeStageDraftAuthority {
    id: String,
    input: Input,
    actor: String,
    session: String,
    expires: i64,
    spec: Option<validation::SpecSubject>,
}
impl std::fmt::Debug for NativeStageDraftAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeStageDraftAuthority")
            .field("authorization_id", &self.id)
            .finish_non_exhaustive()
    }
}
impl NativeStageDraftAuthority {
    pub fn stage(&self) -> Stage {
        self.input.stage
    }
    pub fn allowed_proposal_kinds(&self) -> &'static [&'static str] {
        Self::proposal_kinds(self.stage())
    }
    pub fn proposal_kinds(stage: Stage) -> &'static [&'static str] {
        match stage {
            Stage::Spec => &["spec", "challenge"],
            Stage::Plan => &["plan"],
        }
    }
    pub fn thread_id(&self) -> &str {
        self.input.thread_id.as_str()
    }
    pub fn stage_run_id(&self) -> &str {
        &self.input.stage_run_id
    }
    pub fn project_id(&self) -> &str {
        self.input.project_id.as_str()
    }
    pub fn subject(&self) -> String {
        format!("thread:{}", self.thread_id())
    }
    pub fn authorization_id(&self) -> &str {
        &self.id
    }
}
struct Grant {
    authority: NativeStageDraftAuthority,
    lease: Option<ManagedSpecMcpLease>,
}
#[derive(Default)]
pub struct NativeStageDraftMcp {
    grants: Mutex<HashMap<String, Grant>>,
    chats: chat::ChatGrants,
}
impl NativeStageDraftMcp {
    pub fn is_draft_bearer(bearer: &str) -> bool {
        bearer.starts_with(PREFIX)
    }
    pub(crate) fn authorize(
        &self,
        conn: &Connection,
        input: &Input,
        actor: &str,
        session: &str,
    ) -> rusqlite::Result<View> {
        let now = crate::http_auth::now_unix_ms();
        require_human(conn, actor, session, now)?;
        require_scope(conn, input, Some(input.expected_revision))?;
        let spec = validation::spec_subject(conn, input)?;
        let mut grants = self.grants.lock().map_err(|_| denied())?;
        grants.retain(|_, grant| grant.authority.expires > now);
        if grants.len() >= 128 && !grants.contains_key(input.thread_id.as_str()) {
            return Err(denied());
        }
        if let Some(previous) = grants.remove(input.thread_id.as_str()) {
            retire_row(conn, &previous)?;
        }
        let parent_expiry:i64=conn.query_row("SELECT CAST((julianday(expires_at)-2440587.5)*86400000 AS INTEGER) FROM auth_sessions WHERE session_id=?1",[session],|r|r.get(0))?;
        let authority = NativeStageDraftAuthority {
            id: uuid::Uuid::new_v4().to_string(),
            input: input.clone(),
            actor: actor.into(),
            session: session.into(),
            expires: now.saturating_add(LIFETIME).min(parent_expiry),
            spec,
        };
        let view = view(
            input,
            Some(&authority),
            Status::Authorized,
            authority.spec.as_ref(),
        );
        grants.insert(
            input.thread_id.to_string(),
            Grant {
                authority,
                lease: None,
            },
        );
        Ok(view)
    }
    pub(crate) fn inspect(
        &self,
        conn: &Connection,
        input: &Input,
        actor: &str,
        session: &str,
        revoke: bool,
    ) -> rusqlite::Result<View> {
        let now = crate::http_auth::now_unix_ms();
        require_human(conn, actor, session, now)?;
        require_scope(conn, input, Some(input.expected_revision))?;
        let current_spec = validation::spec_subject(conn, input)?;
        let mut grants = self.grants.lock().map_err(|_| denied())?;
        let grant = grants
            .get(input.thread_id.as_str())
            .filter(|g| same_scope(&g.authority.input, input));
        let available = grant.filter(|g| {
            live(conn, &g.authority, now)
                && g.lease.as_ref().is_none_or(|lease| {
                    lease_live(conn, lease, now)
                        && thread_is_working(conn, &lease.identity.thread_id)
                })
        });
        let result = view(
            input,
            available.map(|g| &g.authority),
            if revoke {
                Status::Revoked
            } else if available.is_some() {
                Status::Authorized
            } else {
                Status::Unavailable
            },
            current_spec.as_ref(),
        );
        if revoke && let Some(old) = grants.remove(input.thread_id.as_str()) {
            retire_row(conn, &old)?;
        }
        Ok(result)
    }
    pub fn authenticate(
        &self,
        conn: &Connection,
        bearer: &str,
    ) -> rusqlite::Result<Option<NativeStageDraftAuthority>> {
        let hash = bearer_hash(bearer);
        let grants = self.grants.lock().map_err(|_| denied())?;
        let now = crate::http_auth::now_unix_ms();
        for grant in grants.values() {
            if let Some(lease) = &grant.lease
                && lease.bearer_hash == hash
                && lease.expires_at_ms > now
                && lease_live(conn, lease, now)
                && live(conn, &grant.authority, now)
            {
                return Ok(Some(grant.authority.clone()));
            }
        }
        Ok(None)
    }
    pub(crate) fn require(
        &self,
        conn: &Connection,
        authority: &NativeStageDraftAuthority,
        card: &str,
    ) -> rusqlite::Result<()> {
        let grants = self.grants.lock().map_err(|_| denied())?;
        let valid = grants.get(authority.thread_id()).is_some_and(|g| {
            g.authority.id == authority.id
                && authority.input.card_id.as_str() == card
                && g.lease
                    .as_ref()
                    .is_some_and(|lease| lease_live(conn, lease, crate::http_auth::now_unix_ms()))
        });
        if !valid || !live(conn, authority, crate::http_auth::now_unix_ms()) {
            return Err(denied());
        }
        Ok(())
    }
    pub(crate) fn lease(
        &self,
        conn: &Connection,
        thread: &str,
        endpoint: &str,
    ) -> rusqlite::Result<Option<ManagedSpecMcpLease>> {
        let mut grants = self.grants.lock().map_err(|_| denied())?;
        let Some(grant) = grants.get_mut(thread) else {
            return Ok(None);
        };
        let now = crate::http_auth::now_unix_ms();
        if !live(conn, &grant.authority, now) {
            return Ok(None);
        }
        if grant.lease.is_some() {
            return Err(denied());
        }
        let mut lease = chat::new_lease(
            thread,
            grant.authority.subject(),
            endpoint,
            grant.authority.expires,
        );
        lease
            .identity
            .stage_run_id
            .clone_from(&grant.authority.input.stage_run_id);
        insert_lease_row(conn, &lease, now)?;
        grant.lease = Some(lease.clone());
        Ok(Some(lease))
    }
    pub(crate) fn retire(
        &self,
        conn: &Connection,
        lease: &ManagedSpecMcpLease,
    ) -> rusqlite::Result<()> {
        self.retire_chat(lease);
        let mut grants = self.grants.lock().map_err(|_| denied())?;
        if grants
            .get(&lease.identity.thread_id)
            .and_then(|g| g.lease.as_ref())
            .is_some_and(|l| l.bearer_hash == lease.bearer_hash)
            && let Some(grant) = grants.remove(&lease.identity.thread_id)
        {
            retire_row(conn, &grant)?;
        }
        Ok(())
    }
}
fn bearer_hash(bearer: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bearer.as_bytes()).into()
}
fn insert_lease_row(
    conn: &Connection,
    lease: &ManagedSpecMcpLease,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO auth_sessions(session_id,subject,scopes,method,client_label,issued_at,expires_at) VALUES(?1,?2,'[]',?3,'Native stage draft agent',?4,?5)",params![lease.identity.session_id,lease.identity.subject,PURPOSE,format_epoch_millis_utc(now),format_epoch_millis_utc(lease.expires_at_ms)])?;
    Ok(())
}
fn live(conn: &Connection, a: &NativeStageDraftAuthority, now: i64) -> bool {
    a.expires > now
        && require_human(conn, &a.actor, &a.session, now).is_ok()
        && require_scope(conn, &a.input, None).is_ok()
        && validation::spec_subject(conn, &a.input).is_ok_and(|current| current == a.spec)
}
/// A leased grant belongs to one turn, so it is used up once the thread stops working.
pub(crate) fn thread_is_working(conn: &Connection, thread: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_runs WHERE thread_id=?1
         AND status IN ('preparing','queued','starting','running','waiting'))",
        [thread],
        |row| row.get(0),
    )
    .unwrap_or(false)
}
fn same_scope(a: &Input, b: &Input) -> bool {
    a.project_id == b.project_id
        && a.card_id == b.card_id
        && a.stage_run_id == b.stage_run_id
        && a.thread_id == b.thread_id
        && a.stage == b.stage
        && a.expected_spec_digest == b.expected_spec_digest
}
fn lease_live(conn: &Connection, lease: &ManagedSpecMcpLease, now: i64) -> bool {
    lease.expires_at_ms>now && conn.query_row("SELECT EXISTS(SELECT 1 FROM auth_sessions WHERE session_id=?1 AND subject=?2 AND method=?3 AND scopes='[]' AND revoked_at IS NULL AND julianday(issued_at)<=julianday(?4) AND julianday(expires_at)>julianday(?4))",
        params![lease.identity.session_id,lease.identity.subject,PURPOSE,format_epoch_millis_utc(now)],|row|row.get::<_,bool>(0)).unwrap_or(false)
}
fn retire_row(conn: &Connection, grant: &Grant) -> rusqlite::Result<()> {
    if let Some(lease) = &grant.lease {
        conn.execute(
            "UPDATE auth_sessions SET revoked_at=?2 WHERE session_id=?1 AND revoked_at IS NULL",
            params![
                lease.identity.session_id,
                format_epoch_millis_utc(crate::http_auth::now_unix_ms())
            ],
        )?;
    }
    Ok(())
}
fn view(
    input: &Input,
    a: Option<&NativeStageDraftAuthority>,
    status: Status,
    spec: Option<&validation::SpecSubject>,
) -> View {
    View {
        stage: input.stage,
        spec_approval_id: spec.map(|s| s.approval_id.clone()),
        spec_digest: spec.map(|s| s.digest.clone()),
        authorization_id: a.map(|a| a.id.clone()),
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        stage_run_id: input.stage_run_id.clone(),
        thread_id: input.thread_id.clone(),
        status,
        allowed_proposal_kinds: match input.stage {
            Stage::Spec => vec!["spec".into(), "challenge".into()],
            Stage::Plan => vec!["plan".into()],
        },
        expires_at: a.map(|a| format_epoch_millis_utc(a.expires)),
        requires_fresh_turn: true,
    }
}
