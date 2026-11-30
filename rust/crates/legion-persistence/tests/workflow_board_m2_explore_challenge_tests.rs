//! Integration tests for M2 `workflow_board_repo` guided exploration & bounded challenge.

use legion_persistence::sqlite::SqliteStore;
use legion_persistence::workflow_board_repo::{
    ChallengeConcernInput, ChallengeStepInput, CreateCardInput, ExploreAnswerInput,
    ExploreStepInput, WorkflowBoardRepoError, challenge_step, create_card, explore_step,
    validate_spec_approval_m2_readiness,
};
use rusqlite::Connection;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seed_card(conn: &Connection, card_id: &str) -> TestResult {
    create_card(
        conn,
        &CreateCardInput {
            card_id,
            revision_id: Box::leak(format!("rev-{card_id}-1").into_boxed_str()),
            project_id: "proj-1",
            title: "M2 Feature",
            brief: "Initial brief",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "guided",
            workspace_strategy_json: "{\"type\":\"root\"}",
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: "{\"acceptanceCriteria\":[{\"id\":\"AC-01\",\"text\":\"Persists\"}]}",
            spec_digest: Some("sha256:spec-1"),
            wireframes_digest: None,
        },
        "2026-11-24T00:00:00Z",
    )?;
    Ok(())
}

fn ans(
    decision_id: &'static str,
    action: &'static str,
    answer: Option<&'static str>,
) -> ExploreAnswerInput<'static> {
    ExploreAnswerInput {
        decision_id,
        action,
        answer,
        prompt: None,
        recommendation: None,
        rationale: None,
    }
}

#[test]
fn native_decision_graph_blocks_resolution_until_current_prerequisites() -> TestResult {
    use legion_persistence::workflow_board_repo::{
        decision_delegation::DecisionPrincipal, decision_graph,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_card(conn, "graph-card")?;
    conn.execute_batch("INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at) VALUES('proj-1','Project','/tmp/graph','[]','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');")?;
    conn.execute_batch("INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES('graph-human','owner','[\"orchestration:operate\"]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z');
        INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,status,created_at,updated_at) VALUES
        ('graph-card','D1','Choose source','unresolved','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z'),
        ('graph-card','D2','Choose consumer','unresolved','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');")?;
    let input = serde_json::from_value(
        serde_json::json!({"cardId":"graph-card","expectedRevision":1,"graph":{"schemaVersion":"legioncode-decisions/v1","nodes":[
            {"decisionId":"D1","kind":"fact","blocking":true,"prerequisiteIds":[]},
            {"decisionId":"D2","kind":"design","blocking":true,"prerequisiteIds":["D1"]}
        ]}}),
    )?;
    decision_graph::record(
        conn,
        &input,
        DecisionPrincipal {
            subject: "owner",
            session: "graph-human",
        },
        "graph-rev-2",
        "2026-11-24T00:00:00Z",
    )?;
    let result = explore_step(
        conn,
        &ExploreStepInput {
            card_id: "graph-card",
            revision_id: "graph-edit-3",
            expected_revision: 2,
            action: None,
            continue_round: None,
            answers: &[ans("D2", "edit", Some("consumer answer"))],
        },
        "2026-11-24T00:00:00Z",
    );
    assert!(
        result.is_err(),
        "a consequential decision cannot resolve before its prerequisite is accepted"
    );
    assert!(decision_graph::require_spec_ready(conn, "graph-card").is_err());
    for (revision, decision, answer) in [
        (2, "D1", "first source"),
        (3, "D2", "first consumer"),
        (4, "D1", "changed source"),
        (5, "D1", "first source"),
        (6, "D2", "reaccepted consumer"),
    ] {
        explore_step(
            conn,
            &ExploreStepInput {
                card_id: "graph-card",
                revision_id: &format!("graph-edit-{}", revision + 1),
                expected_revision: revision,
                action: None,
                continue_round: Some(true),
                answers: &[ans(decision, "edit", Some(answer))],
            },
            "2026-11-24T00:00:00Z",
        )?;
        assert_eq!(
            decision_graph::require_spec_ready(conn, "graph-card").is_ok(),
            revision == 3 || revision == 6
        );
    }
    assert_graph_restore_requires_reacceptance(conn, &input)?;
    assert_invalid_decision_graph_changes(conn, &input)?;
    assert_graph_approval_binding(conn)?;
    Ok(())
}

fn assert_graph_restore_requires_reacceptance(
    conn: &Connection,
    input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        decision_delegation::DecisionPrincipal, decision_graph,
    };
    conn.execute_batch("SAVEPOINT graph_restore_proof")?;
    let mut changed = input.clone();
    changed.expected_revision = 7;
    for (revision, blocking) in [(7, true), (8, false), (9, true)] {
        changed.expected_revision = revision;
        changed.graph.nodes[1].blocking = blocking;
        decision_graph::record(
            conn,
            &changed,
            DecisionPrincipal {
                subject: "owner",
                session: "graph-human",
            },
            &format!("restore-{revision}"),
            "2026-11-24T00:00:00Z",
        )?;
        assert_eq!(
            decision_graph::require_spec_ready(conn, "graph-card").is_ok(),
            revision == 7
        );
    }
    let retained: i64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_decision_graph_resolutions WHERE card_id='graph-card'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(retained, 2);
    let invalidated:i64=conn.query_row("SELECT count(*) FROM workflow_board_decision_graph_resolutions WHERE card_id='graph-card' AND invalidated=1 AND graph_digest=(SELECT json_extract(record_json,'$.digest') FROM workflow_board_decision_graphs WHERE card_id='graph-card')",[],|row|row.get(0))?;
    assert_eq!(invalidated, 2);
    for (revision, decision, answer) in [
        (10, "D1", "first source"),
        (11, "D2", "reaccepted consumer"),
    ] {
        explore_step(
            conn,
            &ExploreStepInput {
                card_id: "graph-card",
                revision_id: &format!("restore-accept-{revision}"),
                expected_revision: revision,
                action: None,
                continue_round: Some(true),
                answers: &[ans(decision, "edit", Some(answer))],
            },
            "2026-11-24T00:00:00Z",
        )?;
        assert_eq!(
            decision_graph::require_spec_ready(conn, "graph-card").is_ok(),
            revision == 11
        );
    }
    conn.execute_batch("ROLLBACK TO graph_restore_proof; RELEASE graph_restore_proof")?;
    Ok(())
}

fn assert_graph_approval_binding(conn: &Connection) -> TestResult {
    use legion_persistence::workflow_board_repo::{ApproveSpecInput, approve_spec, decision_graph};
    let saved = decision_graph::get(conn, "graph-card")?.ok_or("saved graph")?;
    assert!(decision_graph::require_approved(conn, "graph-card").is_err());
    approve_spec(
        conn,
        &ApproveSpecInput {
            card_id: "graph-card",
            revision_id: "graph-approve-7",
            approval_id: "graph-approval",
            expected_revision: 7,
            expected_spec_digest: Some("sha256:spec-1"),
            wireframes_digest: None,
            approved_by: "owner",
        },
        "2026-11-24T00:00:00Z",
    )?;
    let bound:String=conn.query_row("SELECT graph_digest FROM workflow_board_decision_graph_approvals WHERE approval_id='graph-approval'",[],|row|row.get(0))?;
    assert_eq!(bound, saved.digest);
    decision_graph::require_approved(conn, "graph-card")?;
    explore_step(
        conn,
        &ExploreStepInput {
            card_id: "graph-card",
            revision_id: "graph-edit-8",
            expected_revision: 8,
            action: None,
            continue_round: Some(true),
            answers: &[ans("D1", "edit", Some("source after approval"))],
        },
        "2026-11-24T00:00:00Z",
    )?;
    let valid:i64=conn.query_row("SELECT count(*) FROM workflow_board_approvals WHERE card_id='graph-card' AND status='valid'",[],|row|row.get(0))?;
    assert_eq!(valid, 0);
    assert!(decision_graph::require_approved(conn, "graph-card").is_err());
    assert!(decision_graph::require_spec_ready(conn, "graph-card").is_err());
    conn.execute(
        "UPDATE workflow_board_decision_graphs SET record_json='{}' WHERE card_id='graph-card'",
        [],
    )?;
    assert!(decision_graph::get(conn, "graph-card").is_err());
    assert!(decision_graph::require_spec_ready(conn, "graph-card").is_err());
    Ok(())
}

fn assert_invalid_decision_graph_changes(
    conn: &Connection,
    input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        decision_delegation::DecisionPrincipal, decision_graph,
    };
    assert!(
        decision_graph::record(
            conn,
            input,
            DecisionPrincipal {
                subject: "owner",
                session: "graph-human"
            },
            "stale-graph",
            "2026-11-24T00:00:00Z"
        )
        .is_err()
    );
    let saved = decision_graph::get(conn, "graph-card")?.ok_or("saved graph")?;
    for invalid in ["cycle", "duplicate", "missing", "foreign"] {
        let mut changed = input.clone();
        changed.expected_revision = 7;
        match invalid {
            "cycle" => changed.graph.nodes[0].prerequisite_ids.push("D2".into()),
            "duplicate" => changed.graph.nodes.push(changed.graph.nodes[0].clone()),
            "missing" => {
                changed.graph.nodes.pop();
            }
            _ => changed.graph.nodes[1]
                .prerequisite_ids
                .push("foreign-decision".into()),
        }
        assert!(
            decision_graph::record(
                conn,
                &changed,
                DecisionPrincipal {
                    subject: "owner",
                    session: "graph-human"
                },
                "invalid-graph",
                "2026-11-24T00:00:00Z"
            )
            .is_err(),
            "{invalid}"
        );
        assert_eq!(
            decision_graph::get(conn, "graph-card")?,
            Some(saved.clone())
        );
    }
    let mut current = input.clone();
    current.expected_revision = 7;
    conn.execute(
        "UPDATE auth_sessions SET scopes='[]' WHERE session_id='graph-human'",
        [],
    )?;
    assert!(
        decision_graph::record(
            conn,
            &current,
            DecisionPrincipal {
                subject: "owner",
                session: "graph-human"
            },
            "revoked-graph",
            "2026-11-24T00:00:00Z"
        )
        .is_err()
    );
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises discovery, authorization, revocation, rebinding and one-shot consumption in one lifecycle fixture"
)]
fn decision_delegation_storage_has_exact_scope_and_lifecycle() -> TestResult {
    use legion_contracts::{
        ids::WorkflowCardId,
        workflow_board::{
            WorkflowDecisionDelegationAction, WorkflowDecisionDelegationStatus,
            WorkflowDecisionDelegationsInput, WorkflowDelegatedDecisionInput,
        },
    };
    use legion_persistence::workflow_board_repo::decision_delegation::{
        DecisionPrincipal, DelegatedDecision, authorize, consume, list, manage,
    };
    const NOW: &str = "2026-11-24T00:00:00Z";
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed_card(conn, "a")?;
    seed_card(conn, "wrong-card")?;
    conn.execute_batch(
        "INSERT INTO projection_projects(project_id, title, workspace_root, scripts_json, created_at, updated_at)
         VALUES('proj-1','Project','/tmp/project','[]','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
         INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,
             provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
         VALUES('run','a','spec',1,'launch','running',1,'provider','model','full-access','interactive','{}','stage-thread',
             '2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
         INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,
             provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
         VALUES('wrong-run','wrong-card','spec',1,'other-launch','running',1,'provider','model','full-access','default','{}','other-thread',
             '2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
         INSERT INTO workflow_board_decisions(card_id, decision_id, round_index, prompt, recommendation, status, created_at, updated_at)
         VALUES('a', 'question', 1, 'Choose storage', 'SQLite', 'unresolved', '2026-11-24T00:00:00Z', '2026-11-24T00:00:00Z');
         INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES
            ('human','owner','[]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('other-human','owner','[]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('agent','mcp-oauth','[]','mcp','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('other','mcp-oauth','[]','mcp','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('bound','thread:stage-thread','[]','bearer-access-token','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('foreign','thread:other-thread','[]','bearer-access-token','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z'),
            ('expired','thread:stage-thread','[]','bearer-access-token','2026-11-23T00:00:00Z','2026-11-23T01:00:00Z'),
            ('previous','thread:stage-thread','[]','bearer-access-token','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z');
         UPDATE auth_sessions SET client_label='Spec agent' WHERE session_id='bound';
         UPDATE auth_sessions SET revoked_at='2026-11-24T00:00:00Z' WHERE session_id='previous';",
    )?;
    let card = WorkflowCardId::new("a")?;
    let human = DecisionPrincipal {
        subject: "owner",
        session: "human",
    };
    let agent = DecisionPrincipal {
        subject: "mcp-oauth",
        session: "agent",
    };
    let action = WorkflowDecisionDelegationAction::Grant {
        card_id: card.clone(),
        decision_id: "question".into(),
        expected_revision: 1,
        expected_recommendation: "SQLite".into(),
        stage_run_id: "run".into(),
        grantee_session_id: "agent".into(),
        expires_at: None,
    };
    assert!(manage(conn, &action, agent, "forged", NOW).is_err());
    manage(conn, &action, human, "revoked", NOW)?;
    let revoke = WorkflowDecisionDelegationAction::Revoke {
        card_id: card.clone(),
        grant_id: "revoked".into(),
        grant_version: 1,
    };
    let other_human = DecisionPrincipal {
        session: "other-human",
        ..human
    };
    assert!(manage(conn, &revoke, other_human, "", NOW).is_err());
    manage(conn, &revoke, human, "", NOW)?;
    let request = |grant_id: &str| WorkflowDelegatedDecisionInput {
        grant_id: grant_id.into(),
        grant_version: 1,
    };
    let revoked = request("revoked");
    let use_grant = DelegatedDecision {
        request: &revoked,
        agent,
        stage_run_id: "run",
        thread_id: "stage-thread",
    };
    assert!(authorize(conn, &card, 1, use_grant, NOW).is_err());
    manage(conn, &action, human, "one", NOW)?;
    let one = request("one");
    let good = DelegatedDecision {
        request: &one,
        ..use_grant
    };
    let lookup = WorkflowDecisionDelegationsInput {
        card_id: card.clone(),
        stage_run_id: "run".into(),
    };
    let discovery = list(conn, &lookup, human, NOW)?;
    assert_eq!(discovery.eligible_sessions.len(), 1);
    assert_eq!(discovery.eligible_sessions[0].session_id, "bound");
    assert_eq!(
        discovery.eligible_sessions[0].label.as_deref(),
        Some("Spec agent")
    );
    assert!(
        discovery
            .grants
            .iter()
            .any(|entry| entry.status == WorkflowDecisionDelegationStatus::Pending)
    );
    assert!(
        discovery
            .grants
            .iter()
            .any(|entry| entry.status == WorkflowDecisionDelegationStatus::Revoked)
    );
    assert_eq!(
        list(conn, &lookup, other_human, NOW)?.grants,
        Vec::<legion_contracts::workflow_board::WorkflowDecisionDelegationEntry>::new()
    );
    assert!(list(conn, &lookup, agent, NOW).is_err());
    assert!(
        list(
            conn,
            &WorkflowDecisionDelegationsInput {
                card_id: WorkflowCardId::new("wrong-card")?,
                ..lookup.clone()
            },
            human,
            NOW
        )
        .is_err()
    );
    assert!(
        list(
            conn,
            &WorkflowDecisionDelegationsInput {
                stage_run_id: "wrong-run".into(),
                ..lookup.clone()
            },
            human,
            NOW
        )
        .is_err()
    );
    let different_session = DelegatedDecision {
        agent: DecisionPrincipal {
            session: "other",
            ..agent
        },
        ..good
    };
    assert!(authorize(conn, &card, 1, different_session, NOW).is_err());
    assert!(authorize(conn, &card, 2, good, NOW).is_err());
    conn.execute(
        "UPDATE workflow_board_stage_runs SET thread_id='replacement' WHERE id='run'",
        [],
    )?;
    let rebound = DelegatedDecision {
        thread_id: "replacement",
        ..good
    };
    assert!(authorize(conn, &card, 1, rebound, NOW).is_err());
    let rebound_discovery = list(conn, &lookup, human, NOW)?;
    assert_eq!(
        rebound_discovery.eligible_sessions,
        Vec::<legion_contracts::workflow_board::WorkflowDecisionEligibleSession>::new()
    );
    assert!(
        rebound_discovery
            .grants
            .iter()
            .any(|entry| entry.status == WorkflowDecisionDelegationStatus::Inactive)
    );
    conn.execute(
        "UPDATE workflow_board_stage_runs SET thread_id='stage-thread' WHERE id='run'",
        [],
    )?;
    conn.execute("UPDATE workflow_board_decisions SET recommendation='Postgres' WHERE decision_id='question'", [])?;
    assert!(authorize(conn, &card, 1, good, NOW).is_err());
    conn.execute(
        "UPDATE workflow_board_decisions SET recommendation='SQLite' WHERE decision_id='question'",
        [],
    )?;
    conn.execute(
        "UPDATE auth_sessions SET revoked_at=?1 WHERE session_id='agent'",
        [NOW],
    )?;
    assert!(authorize(conn, &card, 1, good, NOW).is_err());
    conn.execute(
        "UPDATE auth_sessions SET revoked_at=NULL WHERE session_id='agent'",
        [],
    )?;
    let tx = conn.unchecked_transaction()?;
    consume(&tx, &card, 1, good, NOW)?;
    tx.rollback()?;
    assert_eq!(
        authorize(conn, &card, 1, good, NOW)?.frozen_answer,
        "SQLite"
    );
    let tx = conn.unchecked_transaction()?;
    consume(&tx, &card, 1, good, NOW)?;
    tx.commit()?;
    assert!(authorize(conn, &card, 1, good, NOW).is_err());
    assert!(
        list(conn, &lookup, human, NOW)?
            .grants
            .iter()
            .any(|entry| entry.status == WorkflowDecisionDelegationStatus::Used)
    );
    assert_eq!(
        conn.query_row("SELECT consumed_by_session_id FROM workflow_board_decision_delegations WHERE grant_id='one'", [], |row| row.get::<_, String>(0))?,
        "agent",
    );
    Ok(())
}

#[test]
fn project_decision_queue_is_scoped_bounded_and_keyset_paged() -> TestResult {
    use legion_contracts::ids::{ProjectId, WorkflowCardId};
    use legion_contracts::workflow_board::{
        WorkflowBoardExplorationDecisionStatus, WorkflowBoardListDecisionsCursor,
        WorkflowBoardListDecisionsInput,
    };
    use legion_persistence::workflow_board_repo::decision_queries::{
        DECISION_PAGE_SIZE, list_project_decisions,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    for card in ["a", "b", "archived", "foreign"] {
        seed_card(conn, card)?;
    }
    conn.execute("UPDATE workflow_board_cards SET archived_at = '2026-11-25T00:00:00Z' WHERE card_id = 'archived'", [])?;
    conn.execute(
        "UPDATE workflow_board_cards SET project_id = 'proj-2' WHERE card_id = 'foreign'",
        [],
    )?;
    for card in ["a", "b", "archived", "foreign"] {
        for index in 0..28 {
            conn.execute(
                "INSERT INTO workflow_board_decisions (card_id, decision_id, round_index, prompt, status, created_at, updated_at)
                 VALUES (?1, ?2, 1, 'Choose storage', ?3, '2026-11-24T00:00:00Z', '2026-11-24T01:00:00Z')",
                rusqlite::params![card, format!("D{index:02}"), if index == 27 { "resolved" } else { "unresolved" }],
            )?;
        }
    }
    let mut input = WorkflowBoardListDecisionsInput {
        project_id: ProjectId::new("proj-1")?,
        status: WorkflowBoardExplorationDecisionStatus::Unresolved,
        cursor: None,
    };
    conn.execute(
        "UPDATE workflow_board_decisions SET updated_at = '2026-11-24T02:00:00Z'
         WHERE card_id = 'a' AND decision_id = 'D26'",
        [],
    )?;
    let first = list_project_decisions(conn, &input)?;
    assert_eq!(first.len(), DECISION_PAGE_SIZE + 1);
    assert_eq!(first[0].decision.card_id, "a");
    assert_eq!(first[0].decision.decision_id, "D26");
    assert_eq!(first[1].decision.decision_id, "D00");
    let last = &first[DECISION_PAGE_SIZE - 1].decision;
    input.cursor = Some(WorkflowBoardListDecisionsCursor {
        updated_at: last.updated_at.clone(),
        card_id: WorkflowCardId::new(&last.card_id)?,
        decision_id: last.decision_id.clone(),
    });
    let tail = list_project_decisions(conn, &input)?;
    assert_eq!(tail.len(), 4);
    assert_eq!(tail[0].decision, first[DECISION_PAGE_SIZE].decision);
    assert_eq!(
        tail.last().ok_or("missing tail")?.decision.decision_id,
        "D26"
    );
    input.status = WorkflowBoardExplorationDecisionStatus::Resolved;
    input.cursor = None;
    conn.execute("UPDATE workflow_board_decisions SET status = 'accepted' WHERE card_id = 'a' AND decision_id = 'D27'", [])?;
    let history = list_project_decisions(conn, &input)?;
    assert_eq!(history.len(), 2);
    assert!(
        history
            .iter()
            .all(|entry| matches!(entry.decision.status.as_str(), "resolved" | "accepted"))
    );
    Ok(())
}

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

fn seed_synthesized_challenge(conn: &rusqlite::Connection, card_id: &str) -> TestResult {
    seed_card(conn, card_id)?;
    let first = challenge_step(
        conn,
        &ChallengeStepInput {
            card_id,
            revision_id: "rev-2",
            challenge_id: "ch-1",
            expected_revision: 1,
            action: "synthesize",
            concerns: &[ChallengeConcernInput {
                id: "C1",
                summary: "Preserve FK",
                why_matters: None,
                evidence: None,
                assumption: None,
                disposition: "answer",
                answer: Some("Verbatim human constraint"),
                reason: None,
                mutated_answer: None,
            }],
            acknowledgement_token: None,
            unresolved_concern_ids: &[],
            manual_answers: None,
            spec_digest: Some("sha256:spec-1"),
            interview_digest: Some("sha256:int-1"),
            source_refs_digest: None,
            synthesis_diff_json: None,
            approved: None,
        },
        "2026-11-24T00:02:00Z",
    )?;
    assert_eq!(first.challenges[0].synthesis_count, 1);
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

fn seed_followup(conn: &Connection) -> TestResult {
    seed_card(conn, "followup")?;
    conn.execute_batch("INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at) VALUES('proj-1','Project','/tmp/project','[]','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
      INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES('human','owner','[]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z');
      INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,status,created_at,updated_at) VALUES('followup','question','Choose storage','unresolved','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');")?;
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
