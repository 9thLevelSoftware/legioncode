use super::*;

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
