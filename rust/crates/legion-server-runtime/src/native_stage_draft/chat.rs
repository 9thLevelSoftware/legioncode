//! Lets the turn started by one person's message in an ordinary chat create one feature card.
use super::{
    Grant, Input, LIFETIME, NativeStageDraftMcp, PREFIX, denied, insert_lease_row, require_human,
};
use crate::managed_spec_mcp::{ManagedSpecMcpIdentity, ManagedSpecMcpLease};
use legion_contracts::{
    ids::{ProjectId, ThreadId, WorkflowCardId},
    workflow_board::WorkflowBoardStageDraftStage as Stage,
};
use legion_persistence::workflow_board_repo::{chat_card_for_thread, chat_message_created_card};
use rusqlite::{Connection, OptionalExtension as _};
use std::{collections::HashMap, sync::Mutex};

/// A queued message can wait behind a long turn before its own turn starts.
const MESSAGE_LIFETIME: i64 = 6 * 60 * 60 * 1000;
const MESSAGE_LIMIT: usize = 512;

#[derive(Clone)]
struct Sender {
    actor: String,
    session: String,
    thread: Option<String>,
    expires: i64,
}

/// Authority to create one feature card for a chat, before that card exists.
#[derive(Clone)]
pub struct ChatFeatureAuthority {
    thread: String,
    message: String,
    project: String,
    actor: String,
    session: String,
    expires: i64,
}
impl std::fmt::Debug for ChatFeatureAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatFeatureAuthority")
            .field("thread", &self.thread)
            .finish_non_exhaustive()
    }
}
impl ChatFeatureAuthority {
    pub fn thread_id(&self) -> &str {
        &self.thread
    }
    pub fn message_id(&self) -> &str {
        &self.message
    }
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn subject(&self) -> String {
        format!("thread:{}", self.thread)
    }
}

#[derive(Default)]
pub(super) struct ChatGrants {
    messages: Mutex<HashMap<String, Sender>>,
    leases: Mutex<HashMap<String, (ChatFeatureAuthority, ManagedSpecMcpLease)>>,
}

impl NativeStageDraftMcp {
    /// Records who sent `message`. Only the turn that message starts can use the record, once.
    pub fn note_chat_message(
        &self,
        conn: &Connection,
        thread: Option<&str>,
        message: &str,
        actor: &str,
        session: &str,
    ) -> rusqlite::Result<()> {
        let now = crate::http_auth::now_unix_ms();
        require_human(conn, actor, session, now)?;
        let mut messages = self.chats.messages.lock().map_err(|_| denied())?;
        messages.retain(|_, sender| sender.expires > now);
        if messages.len() >= MESSAGE_LIMIT
            && let Some(oldest) = messages
                .iter()
                .min_by_key(|(_, sender)| sender.expires)
                .map(|(id, _)| id.clone())
        {
            messages.remove(&oldest);
        }
        messages.insert(
            message.to_owned(),
            Sender {
                actor: actor.to_owned(),
                session: session.to_owned(),
                thread: thread.map(str::to_owned),
                expires: now.saturating_add(MESSAGE_LIFETIME),
            },
        );
        Ok(())
    }

    /// Drops the record of a message the server refused.
    pub fn forget_chat_message(&self, message: &str) {
        if let Ok(mut messages) = self.chats.messages.lock() {
            messages.remove(message);
        }
    }

    /// Leases feature tools to the turn `message` started, or nothing for any other turn.
    pub(crate) fn lease_chat(
        &self,
        conn: &Connection,
        thread: &str,
        message: &str,
        endpoint: &str,
    ) -> rusqlite::Result<Option<ManagedSpecMcpLease>> {
        let sender = {
            let mut messages = self.chats.messages.lock().map_err(|_| denied())?;
            messages.remove(message)
        };
        let now = crate::http_auth::now_unix_ms();
        let Some(sender) = sender.filter(|sender| {
            sender.expires > now && sender.thread.as_deref().is_none_or(|noted| noted == thread)
        }) else {
            return Ok(None);
        };
        require_human(conn, &sender.actor, &sender.session, now)?;
        let Some(project) = ordinary_chat_project(conn, thread)? else {
            return Ok(None);
        };
        let linked = chat_card_for_thread(conn, thread).map_err(|_| denied())?;
        if let Some(card) = linked.filter(|card| !card.finished) {
            if !agent_writes_allowed(conn, &project) {
                return Ok(None);
            }
            let Some(input) = draftable_stage(conn, thread, &card.card_id)? else {
                return Ok(None);
            };
            self.authorize(conn, &input, &sender.actor, &sender.session)?;
            return self.lease(conn, thread, endpoint);
        }
        if chat_message_created_card(conn, message).map_err(|_| denied())? {
            return Ok(None);
        }
        let authority = ChatFeatureAuthority {
            thread: thread.to_owned(),
            message: message.to_owned(),
            project,
            actor: sender.actor,
            session: sender.session,
            expires: now.saturating_add(LIFETIME),
        };
        let lease = new_lease(thread, authority.subject(), endpoint, authority.expires);
        let mut leases = self.chats.leases.lock().map_err(|_| denied())?;
        leases.retain(|_, (held, _)| held.expires > now);
        leases.insert(thread.to_owned(), (authority, lease.clone()));
        Ok(Some(lease))
    }

    pub fn authenticate_chat(
        &self,
        conn: &Connection,
        bearer: &str,
    ) -> rusqlite::Result<Option<ChatFeatureAuthority>> {
        let hash = super::bearer_hash(bearer);
        let held = {
            let leases = self.chats.leases.lock().map_err(|_| denied())?;
            leases
                .values()
                .find(|(_, lease)| lease.bearer_hash == hash)
                .map(|(authority, _)| authority.clone())
        };
        Ok(held.filter(|authority| chat_live(conn, authority)))
    }

    /// Re-checks a chat's authority at the moment it creates the card.
    pub(crate) fn require_chat(
        &self,
        conn: &Connection,
        authority: &ChatFeatureAuthority,
    ) -> rusqlite::Result<()> {
        let held = {
            let leases = self.chats.leases.lock().map_err(|_| denied())?;
            leases
                .get(&authority.thread)
                .is_some_and(|(held, _)| held.message == authority.message)
        };
        if held && chat_live(conn, authority) {
            Ok(())
        } else {
            Err(denied())
        }
    }

    /// Narrows the turn's lease to drafting the card it just created. Its bearer is unchanged.
    pub(crate) fn adopt_created_card(
        &self,
        conn: &Connection,
        authority: &ChatFeatureAuthority,
        input: &Input,
    ) -> rusqlite::Result<()> {
        self.authorize(conn, input, &authority.actor, &authority.session)?;
        let mut grants = self.grants.lock().map_err(|_| denied())?;
        let mut leases = self.chats.leases.lock().map_err(|_| denied())?;
        let Some((_, mut lease)) = leases.remove(&authority.thread) else {
            grants.remove(&authority.thread);
            return Err(denied());
        };
        let Some(Grant {
            authority: draft,
            lease: held,
        }) = grants.get_mut(&authority.thread)
        else {
            return Err(denied());
        };
        lease
            .identity
            .stage_run_id
            .clone_from(&draft.input.stage_run_id);
        lease.expires_at_ms = lease.expires_at_ms.min(draft.expires);
        insert_lease_row(conn, &lease, crate::http_auth::now_unix_ms())?;
        *held = Some(lease);
        Ok(())
    }

    /// The lease the thread's turn holds, for either creating or drafting.
    pub(crate) fn turn_lease(&self, thread: &str) -> Option<ManagedSpecMcpLease> {
        let drafting = self
            .grants
            .lock()
            .ok()?
            .get(thread)
            .and_then(|grant| grant.lease.clone());
        drafting.or_else(|| {
            let leases = self.chats.leases.lock().ok()?;
            leases.get(thread).map(|(_, lease)| lease.clone())
        })
    }

    pub(super) fn retire_chat(&self, lease: &ManagedSpecMcpLease) {
        if let Ok(mut leases) = self.chats.leases.lock()
            && leases
                .get(&lease.identity.thread_id)
                .is_some_and(|(_, held)| held.bearer_hash == lease.bearer_hash)
        {
            leases.remove(&lease.identity.thread_id);
        }
    }
}

fn chat_live(conn: &Connection, authority: &ChatFeatureAuthority) -> bool {
    let now = crate::http_auth::now_unix_ms();
    authority.expires > now
        && require_human(conn, &authority.actor, &authority.session, now).is_ok()
        && ordinary_chat_project(conn, &authority.thread)
            .is_ok_and(|project| project.as_deref() == Some(authority.project.as_str()))
        && chat_card_for_thread(conn, &authority.thread)
            .is_ok_and(|card| card.is_none_or(|card| card.finished))
}

pub(super) fn new_lease(
    thread: &str,
    subject: String,
    endpoint: &str,
    expires_at_ms: i64,
) -> ManagedSpecMcpLease {
    let bearer = format!("{PREFIX}{}", uuid::Uuid::new_v4().simple());
    ManagedSpecMcpLease {
        endpoint: endpoint.into(),
        bearer_hash: super::bearer_hash(&bearer),
        bearer,
        identity: ManagedSpecMcpIdentity {
            session_id: uuid::Uuid::new_v4().to_string(),
            subject,
            stage_run_id: String::new(),
            thread_id: thread.into(),
        },
        expires_at_ms,
    }
}

/// The project of a chat a person started: not a sub-agent, side chat, workflow step, delegated
/// or scheduled thread, and not a thread the board opened for a card's stage.
pub(crate) fn ordinary_chat_project(
    conn: &Connection,
    thread: &str,
) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "WITH chat AS (
           SELECT thread_id, project_id,
                  CASE WHEN json_valid(payload_json) THEN payload_json ELSE '{}' END AS body
           FROM orchestration_v2_projection_threads
           WHERE thread_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL
         )
         SELECT chat.project_id FROM chat
         JOIN projection_projects project ON project.project_id = chat.project_id
         WHERE project.deleted_at IS NULL
           AND json_extract(chat.body, '$.createdBy') = 'user'
           AND json_extract(chat.body, '$.workflowRun') IS NULL
           AND json_extract(chat.body, '$.delegatedFrom') IS NULL
           AND COALESCE(json_extract(chat.body, '$.lineage.relationshipToParent'), '') <> 'subagent'
           AND COALESCE(json_extract(chat.body, '$.lineage.sideChat'), 0) = 0
           AND COALESCE(json_extract(chat.body, '$.lineage.workflowStep'), 0) = 0
           AND NOT EXISTS (
             SELECT 1 FROM workflow_board_stage_runs run
             WHERE run.thread_id = chat.thread_id AND NOT EXISTS (
               SELECT 1 FROM workflow_board_chat_links link
               WHERE link.card_id = run.card_id AND link.thread_id = run.thread_id))",
        [thread],
        |row| row.get(0),
    )
    .optional()
}

/// Agents in Manual and Assist projects may not write to the board. A chat there still sees the
/// create tool, whose refusal lets the agent explain why.
pub(crate) fn agent_writes_allowed(conn: &Connection, project: &str) -> bool {
    use legion_contracts::workbench::AutonomyMode;
    legion_persistence::workbench_repo::get_project_mode_state(conn, project).is_ok_and(|state| {
        !state.is_some_and(|state| {
            matches!(
                state.autonomy_mode,
                AutonomyMode::Manual | AutonomyMode::Assist
            )
        })
    })
}

/// The Spec or Plan stage that `thread` is drafting for its own card right now.
pub(crate) fn draftable_stage(
    conn: &Connection,
    thread: &str,
    card: &str,
) -> rusqlite::Result<Option<Input>> {
    let row = conn
        .query_row(
            "SELECT card.project_id, card.revision, card.spec_digest, run.id, run.stage
             FROM workflow_board_cards card
             JOIN workflow_board_stage_runs run
               ON run.card_id = card.card_id AND run.stage = card.stage
             WHERE card.card_id = ?1 AND run.thread_id = ?2 AND card.status = 'active'
               AND run.stage IN ('spec', 'plan') AND run.status = 'running'
               AND (run.stage = 'spec' OR EXISTS (
                 SELECT 1 FROM workflow_board_approvals approval
                 WHERE approval.card_id = card.card_id AND approval.gate = 'spec'
                   AND approval.status = 'valid' AND run.card_revision >= approval.revision))
             ORDER BY run.attempt DESC LIMIT 1",
            [card, thread],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((project, revision, spec_digest, stage_run_id, stage)) = row else {
        return Ok(None);
    };
    let plan = stage == "plan";
    Ok(Some(Input {
        stage: if plan { Stage::Plan } else { Stage::Spec },
        expected_spec_digest: spec_digest.filter(|_| plan),
        project_id: ProjectId::new(project).map_err(|_| denied())?,
        card_id: WorkflowCardId::new(card).map_err(|_| denied())?,
        stage_run_id,
        thread_id: ThreadId::new(thread).map_err(|_| denied())?,
        expected_revision: u64::try_from(revision).map_err(|_| denied())?,
    }))
}
