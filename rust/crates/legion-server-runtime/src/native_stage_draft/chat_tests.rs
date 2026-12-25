use super::*;
use crate::ManagedSpecMcp;
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    sqlite::SqliteStore,
    workflow_board_repo::link_chat_card,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const CHAT: &str = r#"{"createdBy":"user","lineage":{"relationshipToParent":null}}"#;

struct Fixture {
    store: SqliteStore,
    broker: ManagedSpecMcp,
    session: String,
}
impl Fixture {
    fn new() -> Result<Self> {
        let store = SqliteStore::open_in_memory()?;
        let conn = store.connection();
        conn.execute_batch(
            "INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at)
             VALUES('project','Project','root','[]','now','now');",
        )?;
        let session = issue_scoped_session(
            conn,
            IssueSessionInput::default()
                .with_subject("owner")
                .with_scopes(["orchestration:operate"]),
        )?
        .session_id;
        let broker =
            ManagedSpecMcp::for_listener("127.0.0.1:34567".parse()?).ok_or("no loopback broker")?;
        let fixture = Self {
            store,
            broker,
            session,
        };
        fixture.chat(CHAT)?;
        Ok(fixture)
    }
    fn conn(&self) -> &Connection {
        self.store.connection()
    }
    fn chat(&self, payload: &str) -> Result {
        self.conn().execute(
            "INSERT OR REPLACE INTO orchestration_v2_projection_threads(thread_id,project_id,title,default_provider,runtime_mode,interaction_mode,created_at,updated_at,payload_json)
             VALUES('chat','project','Chat','codex','approval-required','default','now','now',?1)",
            [payload],
        )?;
        Ok(())
    }
    fn send(&self, message: &str) -> Result {
        Ok(self.broker.drafts.note_chat_message(
            self.conn(),
            Some("chat"),
            message,
            "owner",
            &self.session,
        )?)
    }
    fn lease(&self, message: &str) -> Result<Option<ManagedSpecMcpLease>> {
        Ok(self
            .broker
            .lease_for_codex_thread(self.conn(), "chat", message)?)
    }
    fn card(&self, card: &str, stage: &str) -> Result {
        self.conn().execute_batch(&format!(
            "INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at)
             VALUES('{card}','project','Feature','{stage}','active','now','now');
             INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
             VALUES('{card}-{stage}','{card}','{stage}',1,'{card}-{stage}','running',1,'codex','model','approval-required','default','{{}}','chat','now','now');"
        ))?;
        Ok(link_chat_card(
            self.conn(),
            card,
            "chat",
            &format!("{card}-message"),
            "now",
        )?)
    }
}

#[test]
fn only_the_turn_a_persons_message_started_can_create_a_feature() -> Result {
    let f = Fixture::new()?;
    assert!(f.lease("unsent")?.is_none(), "nobody sent this message");
    f.send("first")?;
    assert!(f.lease("other")?.is_none(), "another message's turn");
    let lease = f.lease("first")?.ok_or("lease")?;
    let authority = f
        .broker
        .chat_authority(f.conn(), &lease.bearer)?
        .ok_or("authority")?;
    assert_eq!(authority.thread_id(), "chat");
    assert_eq!(authority.message_id(), "first");
    assert!(
        f.broker.draft_authority(f.conn(), &lease.bearer)?.is_none(),
        "nothing to draft before the feature exists"
    );
    assert!(f.lease("first")?.is_none(), "a replayed turn gets nothing");
    f.broker.retire(f.conn(), &lease)?;
    assert!(
        f.broker.chat_authority(f.conn(), &lease.bearer)?.is_none(),
        "the lease ends with its turn"
    );
    Ok(())
}

#[test]
fn threads_a_person_did_not_start_as_a_chat_get_no_feature_tools() -> Result {
    for payload in [
        r#"{"createdBy":"agent"}"#,
        r#"{"createdBy":"system"}"#,
        r#"{"createdBy":"user","workflowRun":{"runId":"run"}}"#,
        r#"{"createdBy":"user","delegatedFrom":{"threadId":"parent"}}"#,
        r#"{"createdBy":"user","lineage":{"relationshipToParent":"subagent"}}"#,
        r#"{"createdBy":"user","lineage":{"sideChat":true}}"#,
        r#"{"createdBy":"user","lineage":{"workflowStep":true}}"#,
    ] {
        let f = Fixture::new()?;
        f.chat(payload)?;
        f.send("message")?;
        assert!(f.lease("message")?.is_none(), "{payload}");
    }
    let f = Fixture::new()?;
    f.card("board", "spec")?;
    f.conn()
        .execute("DELETE FROM workflow_board_chat_links", [])?;
    f.send("message")?;
    if let Some(lease) = f.lease("message")? {
        assert!(
            !NativeStageDraftMcp::is_draft_bearer(&lease.bearer),
            "a board stage thread keeps only its read-only lease"
        );
    }
    Ok(())
}

#[test]
fn access_is_rechecked_while_the_turn_runs() -> Result {
    for change in [
        "UPDATE auth_sessions SET scopes='[\"orchestration:read\"]' WHERE method<>'native-stage-draft-mcp'",
        "UPDATE auth_sessions SET revoked_at='2026-01-01T00:00:00Z'",
        "UPDATE orchestration_v2_projection_threads SET archived_at='now'",
        "UPDATE orchestration_v2_projection_threads SET deleted_at='now'",
        "UPDATE projection_projects SET deleted_at='now'",
    ] {
        let f = Fixture::new()?;
        f.send("message")?;
        let lease = f.lease("message")?.ok_or("lease")?;
        f.conn().execute(change, [])?;
        assert!(
            f.broker.chat_authority(f.conn(), &lease.bearer)?.is_none(),
            "{change}"
        );
    }
    let f = Fixture::new()?;
    f.conn().execute(
        "UPDATE auth_sessions SET scopes='[\"orchestration:read\"]'",
        [],
    )?;
    assert!(f.send("message").is_err(), "a viewer cannot start one");
    Ok(())
}

#[test]
fn manual_and_assist_projects_keep_agents_off_the_board() -> Result {
    for (mode, allowed) in [
        ("manual", false),
        ("assist", false),
        ("delegate", true),
        ("automate", true),
    ] {
        let f = Fixture::new()?;
        f.card("card", "spec")?;
        f.conn().execute(
            "INSERT INTO workbench_project_modes(project_id,autonomy_mode,policy_overrides_json,updated_at) VALUES('project',?1,'[]','now')",
            [mode],
        )?;
        f.send("message")?;
        assert_eq!(f.lease("message")?.is_some(), allowed, "{mode}");
    }
    Ok(())
}

#[test]
fn a_chat_with_an_unfinished_feature_drafts_it_and_cannot_create_another() -> Result {
    let f = Fixture::new()?;
    f.card("card", "spec")?;
    for message in ["second", "third"] {
        f.send(message)?;
        let lease = f.lease(message)?.ok_or("lease")?;
        assert!(f.broker.chat_authority(f.conn(), &lease.bearer)?.is_none());
        let draft = f
            .broker
            .draft_authority(f.conn(), &lease.bearer)?
            .ok_or("draft authority")?;
        assert_eq!(draft.stage(), Stage::Spec);
        assert_eq!(draft.stage_run_id(), "card-spec");
        f.broker.retire(f.conn(), &lease)?;
    }
    assert!(f.lease("scheduled")?.is_none(), "no person sent this one");

    f.conn().execute(
        "UPDATE workflow_board_cards SET stage='execute' WHERE card_id='card'",
        [],
    )?;
    f.send("later")?;
    assert!(f.lease("later")?.is_none(), "past planning: ordinary chat");

    f.conn().execute(
        "UPDATE workflow_board_cards SET status='shipped' WHERE card_id='card'",
        [],
    )?;
    f.send("next")?;
    let lease = f.lease("next")?.ok_or("lease")?;
    assert!(f.broker.chat_authority(f.conn(), &lease.bearer)?.is_some());
    Ok(())
}
