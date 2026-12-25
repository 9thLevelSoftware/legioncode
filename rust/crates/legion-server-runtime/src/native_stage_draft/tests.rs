use super::*;
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    sqlite::SqliteStore,
};
use serde_json::json;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn fixture() -> Result<(SqliteStore, ManagedSpecMcp, Input, String)> {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    conn.execute_batch("INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at) VALUES('project','Project','root','[]','now','now');
    INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Original','spec','active','now','now');
    INSERT INTO orchestration_v2_projection_threads(thread_id,project_id,title,default_provider,runtime_mode,interaction_mode,created_at,updated_at,payload_json) VALUES('thread','project','Native Spec','codex','approval-required','default','now','now','{}');
    INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at) VALUES('stage','card','spec',1,'launch','running',1,'provider','model','approval-required','default','{}','thread','now','now');")?;
    let human = issue_scoped_session(
        conn,
        IssueSessionInput::default()
            .with_subject("draft-owner")
            .with_scopes(["orchestration:operate"]),
    )?;
    let input: Input = serde_json::from_value(
        json!({"projectId":"project","cardId":"card","stageRunId":"stage","threadId":"thread","expectedRevision":1}),
    )?;
    Ok((
        store,
        ManagedSpecMcp::for_listener("127.0.0.1:34567".parse()?).ok_or("broker")?,
        input,
        human.session_id,
    ))
}
use crate::ManagedSpecMcp;

#[test]
fn draft_authority_is_exact_process_local_and_revalidated_at_commit() -> Result {
    let (store, broker, input, session) = fixture()?;
    let conn = store.connection();
    broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    let lease = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("lease")?;
    assert!(!ManagedSpecMcp::is_managed_bearer(&lease.bearer));
    assert!(broker.authenticate(conn, &lease.bearer)?.is_none());
    let authority = broker
        .draft_authority(conn, &lease.bearer)?
        .ok_or("authority")?;
    let restarted = ManagedSpecMcp::for_listener("127.0.0.1:34567".parse()?).ok_or("broker")?;
    assert!(restarted.draft_authority(conn, &lease.bearer)?.is_none());
    let guard = crate::workflow_board_stage_draft::DraftGuard {
        broker: &broker,
        authority: &authority,
    };
    for changed in ["scopes='[]'", "revoked_at='2026-01-01T00:00:00Z'"] {
        let result =
            crate::workflow_board_stage_draft::guarded_commit(conn, "card", Some(guard), |tx| {
                tx.execute(
                    "UPDATE workflow_board_cards SET title='Forbidden' WHERE card_id='card'",
                    [],
                )
                .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
                tx.execute(
                    &format!("UPDATE auth_sessions SET {changed} WHERE session_id=?1"),
                    [&session],
                )
                .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
                Ok(())
            });
        assert!(result.is_err());
        let title: String = conn.query_row(
            "SELECT title FROM workflow_board_cards WHERE card_id='card'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(title, "Original");
    }
    conn.execute(
        "UPDATE auth_sessions SET scopes='[]' WHERE session_id=?1",
        [&session],
    )?;
    assert!(broker.draft_authority(conn, &lease.bearer)?.is_none());
    Ok(())
}

#[test]
fn native_draft_grants_reject_wrong_scope_expire_and_revoke() -> Result {
    let (store, broker, input, session) = fixture()?;
    let conn = store.connection();
    let mut wrong = input.clone();
    wrong.expected_revision = 2;
    assert!(
        broker
            .drafts
            .authorize(conn, &wrong, "draft-owner", &session)
            .is_err()
    );
    wrong = input.clone();
    wrong.stage_run_id = "foreign-stage".into();
    assert!(
        broker
            .drafts
            .authorize(conn, &wrong, "draft-owner", &session)
            .is_err()
    );
    assert!(
        broker
            .drafts
            .authorize(conn, &input, "thread:thread", &session)
            .is_err()
    );
    broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    let lease = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("lease")?;
    assert!(
        broker
            .lease_for_codex_thread(conn, "thread", "message")
            .is_err()
    );
    let result = broker
        .drafts
        .inspect(conn, &input, "draft-owner", &session, true)?;
    assert_eq!(result.status, Status::Revoked);
    assert!(broker.draft_authority(conn, &lease.bearer)?.is_none());
    broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    let lease = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("fresh lease")?;
    {
        let mut grants = broker.drafts.grants.lock().map_err(|_| "grant lock")?;
        grants.get_mut("thread").ok_or("grant")?.authority.expires = 0;
    }
    assert!(broker.draft_authority(conn, &lease.bearer)?.is_none());
    assert_eq!(
        broker
            .drafts
            .inspect(conn, &input, "draft-owner", &session, false)?
            .status,
        Status::Unavailable
    );
    Ok(())
}

#[test]
fn plan_draft_binds_native_launch_and_exact_accepted_spec_epoch() -> Result {
    let (store, broker, mut input, session) = fixture()?;
    let conn = store.connection();
    input.stage = Stage::Plan;
    let digest = format!("sha256:{}", "a".repeat(64));
    input.expected_spec_digest = Some(digest.clone());
    assert!(
        broker
            .drafts
            .authorize(conn, &input, "draft-owner", &session)
            .is_err()
    );
    conn.execute_batch("UPDATE workflow_board_cards SET stage='plan';
        UPDATE workflow_board_stage_runs SET stage='plan',workflow_run_id='native-plan';
        INSERT INTO workflow_runs(run_id,workflow,version,engine_tag,idempotency_key,title,status,started_at,updated_at,input_json)
        VALUES('native-plan','workflowBoard.plan',1,'rust','launch','Native Plan','running','now','now','{\"projectId\":\"project\",\"cardId\":\"card\",\"stableLaunchKey\":\"launch\"}');
        UPDATE orchestration_v2_projection_threads SET payload_json='{\"createdBy\":\"system\",\"creationSource\":\"server\",\"workflowRun\":{\"workflow\":\"workflowBoard.plan\",\"runId\":\"native-plan\",\"step\":\"plan\"}}';")?;
    conn.execute("UPDATE workflow_board_cards SET spec_digest=?1", [&digest])?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,approved_at) VALUES('accepted-spec','card','spec','valid',1,?1,'now')",[&digest])?;
    let absent = broker
        .drafts
        .inspect(conn, &input, "draft-owner", &session, false)?;
    assert_eq!(absent.status, Status::Unavailable);
    assert_eq!(absent.spec_approval_id.as_deref(), Some("accepted-spec"));
    assert_eq!(absent.spec_digest.as_deref(), Some(digest.as_str()));
    let granted = broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    assert_eq!(granted.allowed_proposal_kinds, ["plan"]);
    let lease = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("Plan lease")?;
    let authority = broker
        .draft_authority(conn, &lease.bearer)?
        .ok_or("Plan authority")?;
    let guard = crate::workflow_board_stage_draft::DraftGuard {
        broker: &broker,
        authority: &authority,
    };
    assert!(guard.require(conn, "card").is_err());
    assert!(
        crate::workflow_board_stage_draft::guarded_commit(conn, "card", Some(guard), |_| Ok(()))
            .is_err()
    );
    crate::workflow_board_stage_draft::guarded_plan_commit(conn, "card", Some(guard), |_| Ok(()))?;
    for changed in [
        "UPDATE auth_sessions SET scopes='[]' WHERE subject='draft-owner'",
        "UPDATE auth_sessions SET revoked_at='2026-01-01T00:00:00Z' WHERE method='native-stage-draft-mcp'",
        "UPDATE workflow_board_approvals SET status='stale' WHERE id='accepted-spec'",
        "UPDATE orchestration_v2_projection_threads SET payload_json='{}'",
    ] {
        let outcome = crate::workflow_board_stage_draft::guarded_plan_commit(
            conn,
            "card",
            Some(guard),
            |tx| {
                tx.execute("UPDATE workflow_board_cards SET title='Forbidden'", [])
                    .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
                tx.execute(changed, [])
                    .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
                Ok(())
            },
        );
        assert!(outcome.is_err());
        assert_eq!(
            conn.query_row(
                "SELECT title FROM workflow_board_cards WHERE card_id='card'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "Original"
        );
    }
    conn.execute_batch("UPDATE workflow_board_approvals SET status='stale' WHERE id='accepted-spec';
        INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,approved_at)
        SELECT 'new-spec-epoch',card_id,gate,'valid',2,artifact_digest,'now' FROM workflow_board_approvals WHERE id='accepted-spec';")?;
    assert!(broker.draft_authority(conn, &lease.bearer)?.is_none());
    let unavailable = broker
        .drafts
        .inspect(conn, &input, "draft-owner", &session, false)?;
    assert_eq!(unavailable.status, Status::Unavailable);
    assert_eq!(
        unavailable.spec_approval_id.as_deref(),
        Some("new-spec-epoch")
    );
    let revoked = broker
        .drafts
        .inspect(conn, &input, "draft-owner", &session, true)?;
    assert_eq!(revoked.spec_digest.as_deref(), Some(digest.as_str()));
    Ok(())
}

#[test]
fn direct_child_lease_revocation_blocks_authentication_and_final_commit() -> Result {
    let (store, broker, input, session) = fixture()?;
    let conn = store.connection();
    broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    assert_eq!(
        broker
            .drafts
            .inspect(conn, &input, "draft-owner", &session, false)?
            .status,
        Status::Authorized
    );
    let lease = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("lease")?;
    conn.execute_batch("INSERT INTO orchestration_v2_projection_runs(run_id,thread_id,ordinal,provider,status,requested_at,payload_json) VALUES('run','thread',1,'codex','running','now','{}')")?;
    for (run_status, shown) in [
        ("running", Status::Authorized),
        ("completed", Status::Unavailable),
    ] {
        conn.execute(
            "UPDATE orchestration_v2_projection_runs SET status=?1",
            [run_status],
        )?;
        assert_eq!(
            broker
                .drafts
                .inspect(conn, &input, "draft-owner", &session, false)?
                .status,
            shown
        );
    }
    let authority = broker
        .draft_authority(conn, &lease.bearer)?
        .ok_or("authority")?;
    let guard = crate::workflow_board_stage_draft::DraftGuard {
        broker: &broker,
        authority: &authority,
    };
    let result =
        crate::workflow_board_stage_draft::guarded_commit(conn, "card", Some(guard), |tx| {
            tx.execute("UPDATE workflow_board_cards SET title='Forbidden'", [])
                .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
            tx.execute(
                "UPDATE auth_sessions SET revoked_at='2026-01-01T00:00:00Z' WHERE session_id=?1",
                [&lease.identity.session_id],
            )
            .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?;
            Ok(())
        });
    assert!(
        result.is_err(),
        "Direct child revocation must roll back a concurrently prepared draft"
    );
    assert_eq!(
        conn.query_row(
            "SELECT title FROM workflow_board_cards WHERE card_id='card'",
            [],
            |r| r.get::<_, String>(0)
        )?,
        "Original"
    );
    legion_persistence::auth_mutations::revoke_session(conn, &lease.identity.session_id)?;
    assert!(broker.draft_authority(conn, &lease.bearer)?.is_none());
    assert!(guard.require(conn, "card").is_err());
    assert_eq!(
        broker
            .drafts
            .inspect(conn, &input, "draft-owner", &session, false)?
            .status,
        Status::Unavailable
    );
    broker
        .drafts
        .authorize(conn, &input, "draft-owner", &session)?;
    assert_eq!(
        broker
            .drafts
            .inspect(conn, &input, "draft-owner", &session, false)?
            .status,
        Status::Authorized
    );
    let fresh = broker
        .lease_for_codex_thread(conn, "thread", "message")?
        .ok_or("fresh lease")?;
    assert_ne!(fresh.identity.session_id, lease.identity.session_id);
    assert!(broker.draft_authority(conn, &fresh.bearer)?.is_some());
    Ok(())
}
