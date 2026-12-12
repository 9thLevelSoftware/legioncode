use super::*;
use crate::{
    auth_mutations::{IssueSessionInput, issue_scoped_session, revoke_session},
    sqlite::SqliteStore,
};
use serde_json::json;
#[path = "integration_ref_journal_recovery_tests.rs"]
mod recovery;

fn input(command: &str) -> Input {
    let sha = super::super::compute_prefixed_sha256(b"identity");
    serde_json::from_value(json!({"projectId":"project","commandId":command,"subject":{
        "authority":{"releaseRevision":4,"candidateId":"candidate","candidateDigest":sha,"baselineId":"baseline","baselineDigest":sha,"evidenceDigest":sha},
        "repositoryDigest":sha,"checkoutDigest":sha,"sourceDigest":sha,"gitRunnerDigest":sha,
        "targetRef":format!("refs/legioncode/integration/{}",super::super::compute_prefixed_sha256(b"project").trim_start_matches("sha256:")),
        "expectedOldCommit":"a".repeat(40),"desiredCommit":"b".repeat(40)}})).expect("exact service-owned fixture")
}
fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("timestamp")
}
fn claim(
    conn: &Connection,
    input: &Input,
    actor: &crate::auth_mutations::IssuedSession,
) -> Result<Claim> {
    match begin(conn, input, &actor.subject, &actor.session_id, now(), "now")? {
        Admission::New(claim) => Ok(claim),
        Admission::Replay(_) => Err(invalid("new fixture claim expected")),
    }
}
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps exact replay, owner and outcome assertions in one journal scenario"
)]
fn authenticated_exact_replay_private_owner_and_known_outcome_are_bound() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("journal");
    let conn = store.connection();
    let actor = issue_scoped_session(conn, IssueSessionInput::default().with_subject("operator"))
        .expect("human");
    let input = input("first");
    let claim = claim(conn, &input, &actor)?;
    assert_eq!(
        current(
            conn,
            &input.subject.repository_digest,
            &input.subject.target_ref
        )?,
        Some(claim.receipt.clone())
    );
    assert!(matches!(
        begin(
            conn,
            &input,
            &actor.subject,
            &actor.session_id,
            now(),
            "later"
        )?,
        Admission::Replay(_)
    ));
    let mut changed = input.clone();
    changed.subject.desired_commit = "c".repeat(40);
    assert!(replay(conn, &changed, &actor.subject, &actor.session_id, now()).is_err());
    let forged = Claim {
        receipt: claim.receipt.clone(),
        owner_token: "foreign-worker".into(),
    };
    assert!(
        finish(
            conn,
            &forged,
            Phase::Advanced,
            Some(&input.subject.desired_commit),
            None,
            "later"
        )
        .is_err()
    );
    assert!(
        finish(
            conn,
            &claim,
            Phase::Advanced,
            input.subject.expected_old_commit.as_deref(),
            None,
            "later"
        )
        .is_err()
    );
    let settled = finish(
        conn,
        &claim,
        Phase::Advanced,
        Some(&input.subject.desired_commit),
        None,
        "later",
    )?;
    assert_eq!(
        replay(conn, &input, &actor.subject, &actor.session_id, now())?,
        Some(settled.clone())
    );
    assert_eq!(
        latest(conn, "project", &input.subject.target_ref)?,
        Some(settled.clone())
    );
    assert!(
        current(
            conn,
            &input.subject.repository_digest,
            &input.subject.target_ref
        )?
        .is_none()
    );
    assert_eq!(
        finish(
            conn,
            &claim,
            Phase::Advanced,
            Some(&input.subject.desired_commit),
            None,
            "still-later"
        )?,
        settled
    );
    assert!(
        finish(
            conn,
            &claim,
            Phase::Unavailable,
            None,
            Some("different result"),
            "later"
        )
        .is_err()
    );
    assert!(revoke_session(conn, &actor.session_id).expect("revoke"));
    assert!(replay(conn, &input, &actor.subject, &actor.session_id, now()).is_err());
    Ok(())
}
#[test]
fn interrupted_and_in_doubt_claims_fence_same_repository_target_after_restart() -> Result<()> {
    let directory = tempfile::tempdir().expect("durable journal");
    let path = directory.path().join("journal.sqlite");
    let expected = {
        let store = SqliteStore::open(&path).expect("journal");
        let conn = store.connection();
        let actor =
            issue_scoped_session(conn, IssueSessionInput::default().with_subject("operator"))
                .expect("human");
        let first = input("first");
        let owned = claim(conn, &first, &actor)?;
        assert!(
            begin(
                conn,
                &input("other"),
                &actor.subject,
                &actor.session_id,
                now(),
                "now"
            )
            .is_err()
        );
        let cross=conn.execute("INSERT INTO product_integration_ref_journal SELECT 'foreign','foreign-project','foreign',repository_digest,target_ref,request_digest,actor,session_id,owner_token_digest,'claimed',record_json,root_path FROM product_integration_ref_journal",[]);
        assert!(cross.is_err());
        let settled = finish(
            conn,
            &owned,
            Phase::InDoubt,
            None,
            Some("Owned process outcome unobserved; never retry"),
            "later",
        )?;
        assert!(
            finish(
                conn,
                &owned,
                Phase::Advanced,
                Some(&first.subject.desired_commit),
                None,
                "later"
            )
            .is_err()
        );
        assert!(
            conn.execute("DELETE FROM product_integration_ref_journal", [])
                .is_err()
        );
        assert!(
            conn.execute(
                "UPDATE product_integration_ref_journal SET owner_token_digest='changed'",
                []
            )
            .is_err()
        );
        settled
    };
    let reopened = SqliteStore::open(&path).expect("cold journal");
    let conn = reopened.connection();
    assert_eq!(get(conn, &expected.claim_id)?, Some(expected.clone()));
    assert_eq!(
        current(
            conn,
            &expected.subject.repository_digest,
            &expected.subject.target_ref
        )?,
        Some(expected)
    );
    Ok(())
}
#[test]
fn shape_and_current_human_grants_fail_closed_without_journal_writes() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("journal");
    let conn = store.connection();
    let actor = issue_scoped_session(conn, IssueSessionInput::default().with_subject("operator"))
        .expect("human");
    for mutation in 0..4 {
        let mut bad = input("bad");
        match mutation {
            0 => bad.subject.target_ref = "refs/heads/main".into(),
            1 => bad.subject.git_runner_digest = "ambient".into(),
            2 => bad.subject.expected_old_commit = Some("a".repeat(64)),
            _ => bad.command_id = " ".into(),
        }
        assert!(begin(conn, &bad, &actor.subject, &actor.session_id, now(), "now").is_err());
    }
    let agent = issue_scoped_session(
        conn,
        IssueSessionInput::default().with_subject("thread:agent"),
    )
    .expect("agent");
    assert!(
        begin(
            conn,
            &input("agent"),
            &agent.subject,
            &agent.session_id,
            now(),
            "now"
        )
        .is_err()
    );
    let reader = issue_scoped_session(
        conn,
        IssueSessionInput {
            subject: Some("reader".into()),
            scopes: vec!["orchestration:read".into()],
            ..IssueSessionInput::default()
        },
    )
    .expect("reader");
    assert!(
        begin(
            conn,
            &input("reader"),
            &reader.subject,
            &reader.session_id,
            now(),
            "now"
        )
        .is_err()
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM product_integration_ref_journal",
            [],
            |r| r.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn lost_worker_keeps_claimed_fence_and_replay_never_mints_an_owner() -> Result<()> {
    let directory = tempfile::tempdir().expect("restart journal");
    let path = directory.path().join("claimed.sqlite");
    let (actor, receipt) = {
        let store = SqliteStore::open(&path).expect("journal");
        let actor = issue_scoped_session(
            store.connection(),
            IssueSessionInput::default().with_subject("operator"),
        )
        .expect("human");
        let owned = claim(store.connection(), &input("lost-worker"), &actor)?;
        (actor, owned.receipt().clone())
    };
    let cold = SqliteStore::open(&path).expect("cold");
    let conn = cold.connection();
    let result = begin(
        conn,
        &input("lost-worker"),
        &actor.subject,
        &actor.session_id,
        now(),
        "later",
    )?;
    match result {
        Admission::Replay(prior) => assert_eq!(prior, receipt),
        Admission::New(_) => panic!("a restarted worker cannot retry an unknown write"),
    }
    assert!(
        begin(
            conn,
            &input("replacement"),
            &actor.subject,
            &actor.session_id,
            now(),
            "later"
        )
        .is_err()
    );
    assert_eq!(
        current(
            conn,
            &receipt.subject.repository_digest,
            &receipt.subject.target_ref
        )?
        .expect("active claim")
        .phase,
        Phase::Claimed
    );
    Ok(())
}
