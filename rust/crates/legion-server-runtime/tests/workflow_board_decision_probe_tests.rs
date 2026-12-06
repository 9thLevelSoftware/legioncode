#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use legion_contracts::workflow_board::{
    WorkflowBoardGetDecisionInvestigationProbeStateInput as StateInput,
    WorkflowBoardRunDecisionInvestigationProbeInput as Input,
    WorkflowDecisionProbeSourceFreshness as Freshness,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use serde_json::json;
use support::{TestResult, setup_m2_board};
const ACTOR: &str = "probe-operator";
#[tokio::test]
async fn operator_probe_records_real_snapshot_without_resolving_and_replays_without_reread()
-> TestResult {
    let mut fixture = Box::pin(setup_probe()).await?;
    if retain_seed(&mut fixture)? {
        return Ok(());
    }
    let Fixture {
        orch,
        board,
        root,
        session,
        saved,
        state_input,
        input,
        ..
    } = fixture;
    let actor = DecisionPrincipal {
        subject: ACTOR,
        session: &session,
    };
    let decision = state_input.decision_id.clone();
    assert_refusals(&orch, &board, &input, &session).await?;
    let result = board
        .run_decision_investigation_probe(&input, actor)
        .await?;
    assert!(!result.replayed);
    assert_eq!(result.source_freshness, Freshness::MeasuredAtReceipt);
    assert_eq!(result.receipt.revision, saved.revision + 1);
    assert!(result.receipt.assessment.sources.iter().all(|s| s.status
        == legion_contracts::workflow_board::WorkflowBoardIntakeSourceStatus::Unchanged));
    assert_session_replay_scope(&orch, &board, &input).await?;
    let original = serde_json::to_value(&result.receipt)?;
    std::fs::write(
        std::path::Path::new(&root).join("README.md"),
        b"Changed since the recorded observation",
    )?;
    let replay = board
        .run_decision_investigation_probe(&input, actor)
        .await?;
    assert!(replay.replayed);
    assert_eq!(replay.source_freshness, Freshness::NotReassessed);
    assert_eq!(serde_json::to_value(replay.receipt)?, original);
    let history = board.get_decision_investigation_probe_state(&state_input)?;
    assert_eq!(history.revision, result.receipt.revision);
    assert_eq!(history.receipts.len(), 1);
    let mut next = input.clone();
    next.command_id = "probe-2".into();
    next.expected_revision = history.revision;
    let second = board.run_decision_investigation_probe(&next, actor).await?;
    assert!(
        second.receipt.assessment.sources.iter().any(|s| s.status
            == legion_contracts::workflow_board::WorkflowBoardIntakeSourceStatus::Changed)
    );
    let history = board.get_decision_investigation_probe_state(&state_input)?;
    assert!(history.receipts[1].stale_reasons.contains(
        &legion_contracts::workflow_board::WorkflowDecisionProbeStaleReason::CardRevisionChanged
    ));
    assert_preserved_decision(&board, &input, &saved, &decision)?;
    let final_revision =
        assert_bounded_history(&board, &input, actor, second.receipt.revision).await?;
    assert_historical_root_replay(&orch, &board, &input, actor).await?;
    let mut conflict = input.clone();
    conflict.expected_revision = second.receipt.revision;
    assert!(
        board
            .run_decision_investigation_probe(&conflict, actor)
            .await
            .is_err()
    );
    let agent = DecisionPrincipal {
        subject: "thread:foreign",
        session: &session,
    };
    assert!(
        board
            .run_decision_investigation_probe(&input, agent)
            .await
            .is_err()
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE auth_sessions SET revoked_at='revoked' WHERE session_id=?1",
            [&session],
        )?;
    }
    assert!(
        board
            .run_decision_investigation_probe(&input, actor)
            .await
            .is_err()
    );
    let state = board.get_decision_investigation_probe_state(&state_input)?;
    assert_eq!(state.receipts.len(), 20);
    assert!(state.truncated);
    assert_eq!(state.revision, final_revision);
    Ok(())
}

struct Fixture {
    temp: Option<tempfile::TempDir>,
    orch: std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: legion_server_runtime::ProjectWorkflowBoardService,
    root: String,
    session: String,
    saved: legion_contracts::workflow_board::WorkflowBoardExploreStepResult,
    state_input: StateInput,
    input: Input,
}
async fn setup_probe() -> Result<Fixture, Box<dyn std::error::Error>> {
    let (temp, orch, board, root) = setup_m2_board()?;
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into(), "filesystem:read".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    let actor = DecisionPrincipal {
        subject: ACTOR,
        session: &session,
    };
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Bounded investigation","sourceType":"codebase","modelSelection":support::replay_model()}))?)?;
    let opened=board.explore_step(&serde_json::from_value(json!({"cardId":created.summary.card_id,"expectedRevision":created.summary.revision,"action":"step"}))?).await?;
    let decision = opened
        .decisions
        .first()
        .ok_or("pending decision")?
        .id
        .clone();
    let saved=board.record_decision_followup(&serde_json::from_value(json!({"cardId":created.summary.card_id,"decisionId":decision,"expectedRevision":opened.revision,"followup":{"kind":"investigation","owner":ACTOR,"revisitWhen":"Before accepting this answer","affectedWork":["manifest assumptions"],"investigation":{"question":"Have captured root files changed?","method":"Compare exact captured root digests","expectedObservation":"Explicit unchanged, changed, missing or unavailable statuses","decisionCriterion":"Human reviews remaining uncertainty"}}}))?,actor).await?;
    let state_input: StateInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":created.summary.card_id,"decisionId":decision}),
    )?;
    let state = board.get_decision_investigation_probe_state(&state_input)?;
    let input: Input = serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":created.summary.card_id,"decisionId":decision,"commandId":"probe-1","expectedRevision":saved.revision,"expectedInvestigationDigest":state.current_investigation_digest,"kind":"intakeSourceFreshness"}),
    )?;
    Ok(Fixture {
        temp: Some(temp),
        orch,
        board,
        root,
        session,
        saved,
        state_input,
        input,
    })
}
fn retain_seed(fixture: &mut Fixture) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(path) = std::env::var_os("LEGION_D03_PROBE_SEED_MANIFEST") else {
        return Ok(false);
    };
    {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE auth_sessions SET revoked_at='withdrawn-seed-setup' WHERE session_id=?1",
            [&fixture.session],
        )?;
    }
    let home = fixture.temp.take().ok_or("seed home")?.keep();
    std::fs::write(
        path,
        serde_json::to_vec_pretty(
            &json!({"home":home,"projectId":fixture.input.project_id,"cardId":fixture.input.card_id,"decisionId":fixture.input.decision_id,"revision":fixture.input.expected_revision,"investigationDigest":fixture.input.expected_investigation_digest,"workspace":fixture.root,"files":["README.md"],"setupGrantWithdrawn":true}),
        )?,
    )?;
    Ok(true)
}

async fn assert_refusals(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Input,
    session: &str,
) -> TestResult {
    let actor = DecisionPrincipal {
        subject: ACTOR,
        session,
    };
    let no_read = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    assert!(
        board
            .run_decision_investigation_probe(
                input,
                DecisionPrincipal {
                    subject: ACTOR,
                    session: &no_read
                }
            )
            .await
            .is_err()
    );
    let mut wrong = input.clone();
    wrong.expected_investigation_digest = legion_workflows::sha256_prefixed(b"changed question");
    assert_eq!(
        board
            .run_decision_investigation_probe(&wrong, actor)
            .await
            .expect_err("changed investigation")
            .code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::RevisionConflict
    );
    let query =
        serde_json::from_value(json!({"projectId":input.project_id,"cardId":input.card_id}))?;
    let assessment = board.assess_intake_sources(&query)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        let original = legion_persistence::workflow_board_repo::decision_probe::subject(
            &conn,
            input.project_id.as_str(),
            input.card_id.as_str(),
            &input.decision_id,
        )?;
        let root: String = conn.query_row(
            "SELECT workspace_root FROM projection_projects WHERE project_id=?1",
            [input.project_id.as_str()],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![input.project_id.as_str(), format!("{root}-relinked")],
        )?;
        let now = legion_persistence::ownership::format_iso8601_utc(std::time::SystemTime::now());
        let error = legion_persistence::workflow_board_repo::decision_probe::commit(
            &conn,
            legion_persistence::workflow_board_repo::decision_probe::CommitContext {
                input,
                actor,
                revision_id: "must-not-commit",
                now: &now,
                expected_root_binding: &original.root_binding,
            },
            assessment,
            |_| Ok(()),
        )
        .expect_err("old root measurement must not rebind at same card revision");
        assert!(matches!(
            error,
            legion_persistence::workflow_board_repo::WorkflowBoardRepoError::RevisionConflict { .. }
        ));
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![input.project_id.as_str(), root],
        )?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_decision_probe_receipts",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
    }
    Ok(())
}
async fn assert_session_replay_scope(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Input,
) -> TestResult {
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into(), "filesystem:read".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    assert!(
        board
            .run_decision_investigation_probe(
                input,
                DecisionPrincipal {
                    subject: ACTOR,
                    session: &session
                }
            )
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn decision_probe_does_not_overwrite_an_external_card_edit() -> TestResult {
    let fixture = Box::pin(setup_probe()).await?;
    let path = std::path::Path::new(&fixture.root)
        .join(".legion/workflows")
        .join(fixture.input.card_id.as_str())
        .join("card.json");
    let mut content: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    content["title"] = json!("External investigation card title");
    std::fs::write(&path, serde_json::to_vec_pretty(&content)?)?;
    let actor = DecisionPrincipal {
        subject: ACTOR,
        session: &fixture.session,
    };
    assert!(
        fixture
            .board
            .run_decision_investigation_probe(&fixture.input, actor)
            .await
            .is_err(),
        "external edits must be reconciled and require a refreshed revision, never silently overwritten"
    );
    let actual: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    assert_eq!(actual["title"], content["title"]);
    let state = fixture
        .board
        .get_decision_investigation_probe_state(&fixture.state_input)?;
    assert_eq!(state.receipts.len(), 0);
    Ok(())
}

fn assert_preserved_decision(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Input,
    saved: &legion_contracts::workflow_board::WorkflowBoardExploreStepResult,
    decision: &str,
) -> TestResult {
    let detail =
        board.get_card_detail(&serde_json::from_value(json!({"cardId":input.card_id}))?)?;
    assert_eq!(detail.spec.spec_digest, saved.card.spec.spec_digest);
    let decision = detail
        .exploration
        .as_ref()
        .ok_or("exploration")?
        .decisions
        .iter()
        .find(|d| d.id == decision)
        .ok_or("decision")?;
    assert!(decision.answer.is_none());
    assert_eq!(
        decision.followup,
        saved
            .decisions
            .iter()
            .find(|d| d.id == decision.id)
            .ok_or("old decision")?
            .followup
    );
    Ok(())
}

async fn assert_bounded_history(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    mut revision: u64,
) -> Result<u64, Box<dyn std::error::Error>> {
    for index in 0..21 {
        let mut next = input.clone();
        next.command_id = format!("history-{index}");
        next.expected_revision = revision;
        revision = board
            .run_decision_investigation_probe(&next, actor)
            .await?
            .receipt
            .revision;
    }
    let state = board.get_decision_investigation_probe_state(&StateInput {
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        decision_id: input.decision_id.clone(),
    })?;
    assert_eq!(state.receipts.len(), 20);
    assert!(state.truncated);
    assert_eq!(state.receipts[0].receipt.input.command_id, "history-20");
    let replay = board.run_decision_investigation_probe(input, actor).await?;
    assert!(replay.replayed);
    assert_eq!(replay.receipt.input, *input);
    Ok(revision)
}
async fn assert_historical_root_replay(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Input,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let root = {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        let root: String = conn.query_row(
            "SELECT workspace_root FROM projection_projects WHERE project_id=?1",
            [input.project_id.as_str()],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![input.project_id.as_str(), format!("{root}-absent")],
        )?;
        root
    };
    let replay = board.run_decision_investigation_probe(input, actor).await?;
    assert!(replay.replayed);
    assert!(replay.stale_reasons.contains(
        &legion_contracts::workflow_board::WorkflowDecisionProbeStaleReason::ProjectRootChanged
    ));
    assert_eq!(replay.source_freshness, Freshness::NotReassessed);
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
            rusqlite::params![input.project_id.as_str(), root],
        )?;
        conn.execute(
            "UPDATE workflow_board_cards SET stage='plan',status='completed' WHERE card_id=?1",
            [input.card_id.as_str()],
        )?;
    }
    let state = board.get_decision_investigation_probe_state(&StateInput {
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        decision_id: input.decision_id.clone(),
    })?;
    assert_eq!(state.receipts.len(), 20);
    let mut next = input.clone();
    next.command_id = "not-in-spec".into();
    next.expected_revision = state.revision;
    assert!(
        board
            .run_decision_investigation_probe(&next, actor)
            .await
            .is_err()
    );
    assert!(
        board
            .run_decision_investigation_probe(input, actor)
            .await?
            .replayed
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET stage='spec',status='active' WHERE card_id=?1",
            [input.card_id.as_str()],
        )?;
    }
    Ok(())
}
