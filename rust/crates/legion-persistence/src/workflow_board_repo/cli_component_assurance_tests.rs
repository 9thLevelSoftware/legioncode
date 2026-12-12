use super::*;
use crate::{
    auth_mutations::{
        IssueSessionInput, IssuedSession, issue_scoped_session_at, revoke_session_at,
    },
    sqlite::SqliteStore,
};
use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceRunSubject as Run,
    WorkflowBoardComponentAssuranceSourceSubject as Source,
};
const NOW: &str = "2026-11-29T00:00:00Z";
type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;
fn hash(text: &str) -> String {
    super::super::invalidation_digests::compute_prefixed_sha256(text.as_bytes())
}
fn source() -> Source {
    Source {
        source_digest: hash("source"),
        assurance_manifest_digest: hash("assurance"),
        spec_manifest_digest: hash("spec-manifest"),
        source_plan_path: ".legion-cli/plans/plan.yaml".into(),
        source_plan_sha256: hash("source-plan"),
        source_method_key: "/acceptanceMappings/0/methods/0".into(),
        source_method_sha256: hash("source-method").trim_start_matches("sha256:").into(),
        criterion_id: "AC1".into(),
        method_id: "M1".into(),
        validator_id: "local-validator".into(),
        asset_entry_id: "local-entry".into(),
        asset_entry_digest: hash("asset").trim_start_matches("sha256:").into(),
    }
}
fn setup(conn: &Connection) -> std::result::Result<IssuedSession, Box<dyn std::error::Error>> {
    let millis = crate::ownership::parse_iso8601_utc_millis(NOW).ok_or("fixed timestamp")?;
    let session = issue_scoped_session_at(
        conn,
        IssueSessionInput::default().with_subject("client:assurance-owner"),
        millis,
    )?;
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,brief,stage,status,revision,spec_json,plan_json,spec_digest,plan_digest,tasks_digest,created_at,updated_at) VALUES('card','project','Card','Exact assurance','execute','active',3,'{}','{}',?1,?2,?3,?4,?4)",params![hash("spec"),hash("plan"),hash("tasks"),NOW])?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,spec_digest,plan_digest,tasks_digest,approved_by,approved_at) VALUES('plan-approval','card','plan','valid',2,?1,?2,?1,?3,'human',?4)",params![hash("plan"),hash("spec"),hash("tasks"),NOW])?;
    Ok(session)
}
fn actor(session: &IssuedSession) -> DecisionPrincipal<'_> {
    DecisionPrincipal {
        subject: &session.subject,
        session: &session.session_id,
    }
}
fn bind_input() -> BindInput {
    BindInput {
        command_id: "bind-command".into(),
        card_id: "card".into(),
        expected_revision: 3,
        expected_binding_digest: None,
        subject: source(),
    }
}
fn run(binding: &Binding) -> ClaimInput {
    ClaimInput {
        claim_id: "claim".into(),
        command_id: "claim-command".into(),
        card_id: "card".into(),
        subject: Run {
            binding_digest: binding.binding_digest.clone(),
            plan_approval_id: "plan-approval".into(),
            native_plan_digest: hash("plan"),
            card_revision: 3,
            method_epoch: "selection-one".into(),
            checkout_digest: hash("checkout"),
            packet_digest: hash("packet").trim_start_matches("sha256:").into(),
            source_snapshot_digest: hash("snapshot"),
        },
    }
}
fn owned(admission: ClaimAdmission) -> std::result::Result<Claim, Box<dyn std::error::Error>> {
    match admission {
        ClaimAdmission::New(claim) => Ok(claim),
        ClaimAdmission::Replay(_) => Err("expected new native capability".into()),
    }
}

#[test]
fn authenticated_binding_is_immutable_and_current_head_uses_exact_cas() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let session = setup(conn)?;
    let millis = crate::ownership::parse_iso8601_utc_millis(NOW).ok_or("timestamp")?;
    for (subject, scopes) in [
        ("client:readonly", vec!["orchestration:read"]),
        ("agent:worker", vec!["orchestration:operate"]),
    ] {
        let denied = issue_scoped_session_at(
            conn,
            IssueSessionInput::default()
                .with_subject(subject)
                .with_scopes(scopes),
            millis,
        )?;
        assert!(bind(conn, &bind_input(), actor(&denied), NOW).is_err());
    }
    let original = bind(conn, &bind_input(), actor(&session), NOW)?;
    assert_eq!(bind(conn, &bind_input(), actor(&session), NOW)?, original);
    let mut changed = bind_input();
    changed.subject.asset_entry_digest = hash("different asset");
    assert!(bind(conn, &changed, actor(&session), NOW).is_err());
    changed.command_id = "second-binding".into();
    assert!(bind(conn, &changed, actor(&session), NOW).is_err());
    changed.expected_binding_digest = Some(original.binding_digest.clone());
    let second = bind(conn, &changed, actor(&session), NOW)?;
    assert_ne!(second.binding_digest, original.binding_digest);
    assert_eq!(current_binding(conn, "card")?, Some(second));
    assert!(bind(conn, &bind_input(), actor(&session), NOW).is_err());
    assert!(
        conn.execute(
            "UPDATE workflow_board_component_assurance_bindings SET record_json='{}'",
            []
        )
        .is_err()
    );
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises one claim from uncertain process state through exact owner settlement"
)]
fn claim_fences_unknown_process_and_only_exact_native_owner_settles() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let session = setup(conn)?;
    let binding = bind(conn, &bind_input(), actor(&session), NOW)?;
    let input = run(&binding);
    let owner = owned(claim(conn, &input, actor(&session), NOW)?)?;
    assert!(matches!(
        claim(conn, &input, actor(&session), NOW)?,
        ClaimAdmission::Replay(Receipt {
            phase: Phase::Claimed,
            ..
        })
    ));
    let mut other = input.clone();
    other.claim_id = "other".into();
    other.command_id = "other-command".into();
    assert!(matches!(
        claim(conn, &other, actor(&session), NOW),
        Err(Error::PreconditionFailed(_))
    ));
    assert!(has_claim_for_checkout(
        conn,
        &input.subject.checkout_digest
    )?);
    let peer = other_card(conn, &session)?;
    assert!(matches!(
        claim(conn, &peer, actor(&session), NOW),
        Err(Error::PreconditionFailed(_))
    ));
    let mut separate = peer;
    separate.subject.checkout_digest = hash("different checkout");
    let independent = owned(claim(conn, &separate, actor(&session), NOW)?)?;
    settle_ended_unavailable(
        conn,
        &independent,
        "Independent checkout ended without result",
        NOW,
    )?;
    let mut rebound = bind_input();
    rebound.command_id = "rebind".into();
    rebound.expected_binding_digest = Some(binding.binding_digest.clone());
    assert!(bind(conn, &rebound, actor(&session), NOW).is_err());
    assert!(
        conn.execute("DELETE FROM workflow_board_cards WHERE card_id='card'", [])
            .is_err()
    );
    let passed = Outcome {
        knowledge_inputs: vec![],
        result: Verdict::Passed,
        evidence_digest: Some(hash("measured runner evidence")),
        note: "Native process observed success".into(),
    };
    let mut forged = input.subject.clone();
    forged.method_epoch = "selection-two".into();
    assert!(settle_native(conn, &owner, &forged, &passed, NOW).is_err());
    let receipt = settle_native(conn, &owner, &input.subject, &passed, NOW)?;
    assert_eq!(receipt.phase, Phase::Settled);
    assert_eq!(
        settle_native(conn, &owner, &input.subject, &passed, NOW)?,
        receipt
    );
    assert!(settle_ended_unavailable(conn, &owner, "Cannot rewrite terminal result", NOW).is_err());
    assert!(matches!(
        claim(conn, &input, actor(&session), NOW)?,
        ClaimAdmission::Replay(Receipt {
            phase: Phase::Settled,
            ..
        })
    ));
    let next = owned(claim(conn, &other, actor(&session), NOW)?)?;
    assert_eq!(
        latest_receipt(conn, "card", &binding.binding_digest)?
            .ok_or("latest claim")?
            .phase,
        Phase::Claimed
    );
    conn.execute(
        "UPDATE workflow_board_cards SET revision=4 WHERE card_id='card'",
        [],
    )?;
    let millis = crate::ownership::parse_iso8601_utc_millis(NOW).ok_or("timestamp")?;
    assert!(revoke_session_at(conn, &session.session_id, millis)?);
    assert!(settle_native(conn, &next, &other.subject, &passed, NOW).is_err());
    let unavailable = settle_ended_unavailable(
        conn,
        &next,
        "Process ended; current grant and native subject changed",
        NOW,
    )?;
    assert_eq!(
        unavailable.outcome.ok_or("outcome")?.result,
        Verdict::Unavailable
    );
    assert_eq!(
        latest_receipt(conn, "card", &binding.binding_digest)?
            .ok_or("latest settlement")?
            .input
            .claim_id,
        other.claim_id
    );
    Ok(())
}

#[test]
fn cold_unknown_claim_preserves_fence_without_recreating_owner_capability() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("assurance.sqlite");
    let (session, input) = {
        let store = SqliteStore::open(&path)?;
        let conn = store.connection();
        let session = setup(conn)?;
        let binding = bind(conn, &bind_input(), actor(&session), NOW)?;
        let input = run(&binding);
        let _owner = owned(claim(conn, &input, actor(&session), NOW)?)?;
        (session, input)
    };
    let cold = SqliteStore::open(&path)?;
    let conn = cold.connection();
    assert!(matches!(
        claim(conn, &input, actor(&session), NOW)?,
        ClaimAdmission::Replay(Receipt {
            phase: Phase::Claimed,
            ..
        })
    ));
    let mut changed = input;
    changed.claim_id = "restart".into();
    changed.command_id = "restart-command".into();
    assert!(matches!(
        claim(conn, &changed, actor(&session), NOW),
        Err(Error::PreconditionFailed(_))
    ));
    assert_eq!(
        get_receipt(conn, "claim")?.ok_or("claim")?.phase,
        Phase::Claimed
    );
    Ok(())
}

fn other_card(
    conn: &Connection,
    session: &IssuedSession,
) -> std::result::Result<ClaimInput, Box<dyn std::error::Error>> {
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,brief,stage,status,revision,spec_json,plan_json,spec_digest,plan_digest,tasks_digest,created_at,updated_at) SELECT 'other-card',project_id,title,brief,stage,status,revision,spec_json,plan_json,spec_digest,plan_digest,tasks_digest,created_at,updated_at FROM workflow_board_cards WHERE card_id='card'",[])?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,spec_digest,plan_digest,tasks_digest,approved_by,approved_at) SELECT 'other-plan','other-card',gate,status,revision,artifact_digest,spec_digest,plan_digest,tasks_digest,approved_by,approved_at FROM workflow_board_approvals WHERE id='plan-approval'",[])?;
    let mut input = bind_input();
    input.card_id = "other-card".into();
    input.command_id = "bind-other".into();
    let binding = bind(conn, &input, actor(session), NOW)?;
    let mut claim = run(&binding);
    claim.card_id = "other-card".into();
    claim.claim_id = "peer-claim".into();
    claim.command_id = "peer-command".into();
    claim.subject.plan_approval_id = "other-plan".into();
    Ok(claim)
}

#[test]
fn receipt_authority_rejects_forged_commitment_schema_and_raw_phase() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let session = setup(conn)?;
    let binding = bind(conn, &bind_input(), actor(&session), NOW)?;
    let input = run(&binding);
    let owner = owned(claim(conn, &input, actor(&session), NOW)?)?;
    for mutation in 0..4 {
        let mut receipt = owner.receipt().clone();
        receipt.phase = Phase::Settled;
        receipt.outcome = Some(Outcome {
            knowledge_inputs: vec![],
            result: Verdict::Unavailable,
            evidence_digest: None,
            note: "Known no process was started".into(),
        });
        receipt.settled_at = Some(NOW.into());
        match mutation {
            0 => receipt.schema_version = "forged-schema".into(),
            1 => receipt.input.subject.checkout_digest = hash("forged checkout"),
            2 => receipt.outcome = None,
            _ => {}
        }
        receipt.receipt_digest.clear();
        receipt.receipt_digest = digest(&receipt)?;
        if mutation == 3 {
            receipt.receipt_digest = hash("forged receipt commitment");
        }
        conn.execute_batch("SAVEPOINT corrupt_receipt")?;
        conn.execute("UPDATE workflow_board_component_assurance_claims SET phase='settled',record_json=?1 WHERE claim_id='claim'",[encode(&receipt)?])?;
        assert!(get_receipt(conn, "claim").is_err());
        assert!(latest_receipt(conn, "card", &binding.binding_digest).is_err());
        conn.execute_batch("ROLLBACK TO corrupt_receipt; RELEASE corrupt_receipt")?;
    }
    let ended = settle_ended_unavailable(conn, &owner, "Known no process was started", NOW)?;
    assert_eq!(get_receipt(conn, "claim")?, Some(ended));
    Ok(())
}

#[test]
fn refresh_timestamp_changes_only_for_new_events_without_changing_revision() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let session = setup(conn)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at='2026-11-28T23:59:59Z' WHERE card_id='card'",
        [],
    )?;
    let binding = bind(conn, &bind_input(), actor(&session), NOW)?;
    let version = |conn: &Connection| {
        conn.query_row(
            "SELECT revision,updated_at FROM workflow_board_cards WHERE card_id='card'",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
    };
    assert_eq!(version(conn)?, (3, NOW.into()));
    bind(conn, &bind_input(), actor(&session), "2026-11-29T00:00:01Z")?;
    assert_eq!(version(conn)?, (3, NOW.into()));
    let input = run(&binding);
    let owner = owned(claim(
        conn,
        &input,
        actor(&session),
        "2026-11-29T00:00:02Z",
    )?)?;
    assert_eq!(version(conn)?, (3, "2026-11-29T00:00:02Z".into()));
    assert!(matches!(
        claim(conn, &input, actor(&session), "2026-11-29T00:00:03Z")?,
        ClaimAdmission::Replay(_)
    ));
    assert_eq!(version(conn)?, (3, "2026-11-29T00:00:02Z".into()));
    let terminal =
        settle_ended_unavailable(conn, &owner, "No process started", "2026-11-29T00:00:04Z")?;
    assert_eq!(version(conn)?, (3, "2026-11-29T00:00:04Z".into()));
    assert_eq!(
        settle_ended_unavailable(conn, &owner, "No process started", "2026-11-29T00:00:05Z")?,
        terminal
    );
    assert_eq!(version(conn)?, (3, "2026-11-29T00:00:04Z".into()));
    Ok(())
}
