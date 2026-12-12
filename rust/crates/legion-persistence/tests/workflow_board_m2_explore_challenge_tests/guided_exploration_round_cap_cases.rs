use super::*;

#[test]
fn guided_exploration_round_cap_continue_gate_pause_and_cas_race() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_card(conn, "card-exp")?;

    assert!(matches!(
        explore_step(
            conn,
            &ExploreStepInput {
                card_id: "card-exp",
                revision_id: "rev-bad",
                expected_revision: 1,
                action: None,
                continue_round: None,
                answers: &[
                    ans("D1", "edit", Some("A")),
                    ans("D2", "edit", Some("B")),
                    ans("D3", "edit", Some("C")),
                    ans("D4", "edit", Some("D")),
                ],
            },
            "2026-11-24T00:01:00Z",
        ),
        Err(WorkflowBoardRepoError::InvalidInput(_))
    ));

    let paused = explore_step(
        conn,
        &ExploreStepInput {
            card_id: "card-exp",
            revision_id: "rev-2",
            expected_revision: 1,
            action: Some("pause"),
            continue_round: None,
            answers: &[ans("D1", "edit", Some("Use WAL")), ans("D2", "pause", None)],
        },
        "2026-11-24T00:01:00Z",
    )?;
    assert_eq!(paused.card_detail.card.revision, 2);
    assert_eq!(paused.card_detail.card.status, "paused");
    assert_eq!(paused.card_detail.approvals.len(), 0);
    assert!(
        validate_spec_approval_m2_readiness(conn, "card-exp", &paused.card_detail.card.spec_json)
            .is_err()
    );

    let resolved = explore_step(
        conn,
        &ExploreStepInput {
            card_id: "card-exp",
            revision_id: "rev-3",
            expected_revision: 2,
            action: Some("resume"),
            continue_round: None,
            answers: &[ans("D2", "edit", Some("In-memory LRU"))],
        },
        "2026-11-24T00:02:00Z",
    )?;
    assert_eq!(resolved.card_detail.card.status, "active");

    assert!(matches!(
        explore_step(
            conn,
            &ExploreStepInput {
                card_id: "card-exp",
                revision_id: "rev-gate",
                expected_revision: 3,
                action: None,
                continue_round: None,
                answers: &[ans("D3", "edit", Some("X"))],
            },
            "2026-11-24T00:03:00Z",
        ),
        Err(WorkflowBoardRepoError::PreconditionFailed(_))
    ));

    let r2 = explore_step(
        conn,
        &ExploreStepInput {
            card_id: "card-exp",
            revision_id: "rev-4",
            expected_revision: 3,
            action: None,
            continue_round: Some(true),
            answers: &[ans("D3", "edit", Some("X"))],
        },
        "2026-11-24T00:04:00Z",
    )?;
    assert_eq!(r2.exploration_rounds.len(), 2);
    assert!(matches!(
        explore_step(
            conn,
            &ExploreStepInput {
                card_id: "card-exp",
                revision_id: "rev-stale",
                expected_revision: 3,
                action: None,
                continue_round: Some(true),
                answers: &[ans("D4", "edit", Some("Y"))],
            },
            "2026-11-24T00:05:00Z",
        ),
        Err(WorkflowBoardRepoError::RevisionConflict { .. })
    ));
    validate_spec_approval_m2_readiness(conn, "card-exp", &r2.card_detail.card.spec_json)?;
    Ok(())
}

#[test]
fn challenge_blocks_self_approval_and_second_synthesis_pass() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_synthesized_challenge(conn, "card-ch")?;

    assert!(
        challenge_step(
            conn,
            &ChallengeStepInput {
                card_id: "card-ch",
                revision_id: "r-self",
                challenge_id: "ch-1",
                expected_revision: 2,
                action: "complete",
                concerns: &[],
                acknowledgement_token: None,
                unresolved_concern_ids: &[],
                manual_answers: None,
                spec_digest: None,
                interview_digest: None,
                source_refs_digest: None,
                synthesis_diff_json: None,
                approved: Some(true),
            },
            "2026-11-24T00:02:30Z",
        )
        .is_err()
    );

    assert!(matches!(
        challenge_step(
            conn,
            &ChallengeStepInput {
                card_id: "card-ch",
                revision_id: "rev-3",
                challenge_id: "ch-1",
                expected_revision: 2,
                action: "synthesize",
                concerns: &[],
                acknowledgement_token: None,
                unresolved_concern_ids: &[],
                manual_answers: None,
                spec_digest: None,
                interview_digest: None,
                source_refs_digest: None,
                synthesis_diff_json: None,
                approved: None,
            },
            "2026-11-24T00:03:00Z",
        ),
        Err(WorkflowBoardRepoError::PreconditionFailed(_))
    ));
    Ok(())
}

#[test]
fn challenge_manual_fallback_requires_zero_unresolved_and_three_answers() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_synthesized_challenge(conn, "card-fb")?;

    assert!(
        challenge_step(
            conn,
            &ChallengeStepInput {
                card_id: "card-fb",
                revision_id: "rev-3b",
                challenge_id: "ch-1",
                expected_revision: 2,
                action: "manualFallback",
                concerns: &[],
                acknowledgement_token: Some("I acknowledge"),
                unresolved_concern_ids: &["C99"],
                manual_answers: Some(&["a", "b", "c"]),
                spec_digest: None,
                interview_digest: None,
                source_refs_digest: None,
                synthesis_diff_json: None,
                approved: None,
            },
            "2026-11-24T00:03:00Z",
        )
        .is_err()
    );

    let fb = challenge_step(
        conn,
        &ChallengeStepInput {
            card_id: "card-fb",
            revision_id: "rev-4",
            challenge_id: "ch-1",
            expected_revision: 2,
            action: "manualFallback",
            concerns: &[],
            acknowledgement_token: Some("I acknowledge"),
            unresolved_concern_ids: &[],
            manual_answers: Some(&["Measurable", "Rollback", "Compatible"]),
            spec_digest: None,
            interview_digest: None,
            source_refs_digest: None,
            synthesis_diff_json: None,
            approved: None,
        },
        "2026-11-24T00:04:00Z",
    )?;
    assert_eq!(fb.challenges[0].status, "manual_fallback");
    Ok(())
}

#[test]
fn decision_followup_persists_without_resolving_or_rewriting_commitments() -> TestResult {
    use legion_contracts::{
        ids::WorkflowCardId, workflow_board::WorkflowBoardRecordDecisionFollowupInput,
    };
    use legion_persistence::workflow_board_repo::{
        decision_delegation::DecisionPrincipal, decision_followup,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_followup(conn)?;
    let input: WorkflowBoardRecordDecisionFollowupInput = serde_json::from_value(
        serde_json::json!({"cardId":"followup","decisionId":"question","expectedRevision":1,"followup":{"kind":"investigation","owner":"Maintainer","revisitWhen":"After probe","affectedWork":["Storage implementation"],"investigation":{"question":"Can storage survive restart?","method":"Restart local fixture","expectedObservation":"Data retained","decisionCriterion":"Retain all fixture records","outcome":{"observation":"Still inconclusive","limitations":"Single local fixture","evidenceRefs":["probe-log"]}}}}),
    )?;
    conn.execute_batch("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,approved_at) VALUES('retained-approval','followup','spec','valid',1,'sha256:spec-1','2026-11-24T00:00:00Z');")?;
    let actor = DecisionPrincipal {
        subject: "owner",
        session: "human",
    };
    decision_followup::record(
        conn,
        &input,
        actor,
        "followup-rev-2",
        "2026-11-24T00:01:00Z",
    )?;
    let state: (String, Option<String>, String) = conn.query_row(
        "SELECT status,answer,followup_json FROM workflow_board_decisions WHERE card_id='followup'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(state.0, "unresolved");
    assert_eq!(state.1, None);
    let approval: String = conn.query_row(
        "SELECT status FROM workflow_board_approvals WHERE id='retained-approval'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(approval, "valid");
    let reloaded =
        legion_persistence::workflow_board_repo::get_card_planning_detail(conn, "followup")?;
    assert_eq!(
        reloaded.decisions[0].followup_json.as_deref(),
        Some(state.2.as_str())
    );
    assert!(
        validate_spec_approval_m2_readiness(conn, "followup", &reloaded.card_detail.card.spec_json)
            .is_err()
    );

    let value: serde_json::Value = serde_json::from_str(&state.2)?;
    assert_eq!(value["recordedBy"], "owner");
    assert_eq!(value["cardRevision"], 2);
    assert!(
        decision_followup::record(conn, &input, actor, "stale", "2026-11-24T00:02:00Z").is_err()
    );
    let clear = WorkflowBoardRecordDecisionFollowupInput {
        card_id: WorkflowCardId::new("followup")?,
        decision_id: "question".into(),
        expected_revision: 2,
        followup: None,
    };
    assert!(
        decision_followup::record(
            conn,
            &clear,
            DecisionPrincipal {
                subject: "thread:agent",
                session: "human"
            },
            "wrong-actor",
            "2026-11-24T00:02:00Z"
        )
        .is_err()
    );
    decision_followup::record(
        conn,
        &clear,
        actor,
        "followup-rev-3",
        "2026-11-24T00:02:00Z",
    )?;
    let cleared: Option<String> = conn.query_row(
        "SELECT followup_json FROM workflow_board_decisions WHERE card_id='followup'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(cleared, None);
    let payload: String = conn.query_row(
        "SELECT payload_json FROM workflow_board_revisions WHERE id='followup-rev-3'",
        [],
        |row| row.get(0),
    )?;
    assert!(payload.contains("Still inconclusive"));
    conn.execute("UPDATE workflow_board_decisions SET status='resolved',answer='Accepted separately' WHERE card_id='followup'",[])?;
    let mut resolved = clear;
    resolved.expected_revision = 3;
    assert!(
        decision_followup::record(conn, &resolved, actor, "resolved", "2026-11-24T00:03:00Z")
            .is_err()
    );
    Ok(())
}
