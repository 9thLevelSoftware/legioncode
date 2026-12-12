//! Integration tests for M2 `workflow_board_repo` guided exploration & bounded challenge.

#[path = "workflow_board_m2_explore_challenge_tests/guided_exploration_round_cap_cases.rs"]
mod guided_exploration_round_cap_cases;
#[path = "workflow_board_m2_explore_challenge_tests/native_decision_graph_blocks_cases.rs"]
mod native_decision_graph_blocks_cases;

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

fn seed_followup(conn: &Connection) -> TestResult {
    seed_card(conn, "followup")?;
    conn.execute_batch("INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at) VALUES('proj-1','Project','/tmp/project','[]','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
      INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES('human','owner','[]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z');
      INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,status,created_at,updated_at) VALUES('followup','question','Choose storage','unresolved','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');")?;
    Ok(())
}
