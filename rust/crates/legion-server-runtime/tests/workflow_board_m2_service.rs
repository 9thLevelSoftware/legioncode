#![forbid(unsafe_code)]
//! M2 `ProjectWorkflowBoardService` tests: brownfield brief intake, `.git` rejection, wireframes,
//! resumable guided exploration, bounded challenge synthesis, and non-UI fallback / `startStage("spec")`.

#[path = "workflow_board_m2_support/spec_helpers.rs"]
mod spec_helpers;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::path::Path;

use legion_contracts::ids::ProjectId;
use legion_contracts::orchestration::PatchValue;
use legion_contracts::policy::RuntimeMode;
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardApprovalStatus, WorkflowBoardApproveSpecInput,
    WorkflowBoardAssistanceMode, WorkflowBoardChallengeConcernResponse,
    WorkflowBoardChallengeDisposition, WorkflowBoardChallengeStatus,
    WorkflowBoardChallengeStepAction, WorkflowBoardChallengeStepAnswers,
    WorkflowBoardChallengeStepInput, WorkflowBoardCreateCardInput, WorkflowBoardExploreStepAction,
    WorkflowBoardExploreStepInput, WorkflowBoardGetCardInput, WorkflowBoardIntakeGoal,
    WorkflowBoardRequestErrorCode, WorkflowBoardSpecSourceType, WorkflowBoardStageRunStage,
    WorkflowBoardStartStageInput, WorkflowBoardUpdateSpecInput,
};
use spec_helpers::{ch_step_req, concern, run_challenge_synthesis, run_explore_pause_resume};
use workflow_board_m2_support::{TestResult, reopen_m2_board, replay_model, setup_m2_board};

#[tokio::test]
async fn decision_graph_service_journals_exact_native_contract_and_preserves_readback() -> TestResult
{
    use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
    use serde_json::json;
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Scoped decisions","brief":"Choose and preserve a storage boundary","sourceType":"idea","assistanceMode":"guided"}))?)?;
    let card = created.summary.card_id;
    let seeded = board
        .explore_step(&serde_json::from_value(
            json!({"cardId":card,"expectedRevision":created.summary.revision,"action":"step"}),
        )?)
        .await?;
    assert!(seeded.decisions.len() >= 2);
    let human = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("graph-owner"),
        )?
    };
    let nodes:Vec<_>=seeded.decisions.iter().enumerate().map(|(index,decision)|json!({"decisionId":decision.id,"kind":"design","blocking":true,"prerequisiteIds":if index==1 {vec![seeded.decisions[0].id.clone()]} else {vec![]}})).collect();
    let input = serde_json::from_value(
        json!({"cardId":card,"expectedRevision":seeded.revision,"graph":{"schemaVersion":"legioncode-decisions/v1","nodes":nodes}}),
    )?;
    let recorded = board
        .set_decision_graph(
            &input,
            DecisionPrincipal {
                subject: &human.subject,
                session: &human.session_id,
            },
        )
        .await?;
    let loaded = board
        .get_decision_graph(&serde_json::from_value(
            json!({"cardId":card,"projectId":"proj-board-1"}),
        )?)?
        .ok_or("graph")?;
    assert_eq!(recorded, loaded);
    let artifact = Path::new(&root)
        .join(".legion/workflows")
        .join(card.as_str())
        .join("decision-graph.json");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&artifact)?)?,
        serde_json::to_value(&recorded.graph)?
    );
    let before = fs::read(&artifact)?;
    assert!(
        board
            .set_decision_graph(
                &input,
                DecisionPrincipal {
                    subject: &human.subject,
                    session: &human.session_id
                }
            )
            .await
            .is_err()
    );
    assert_eq!(fs::read(artifact)?, before);
    Ok(())
}

#[tokio::test]
async fn delegated_spec_decision_settles_exact_recommendation_after_normal_advice() -> TestResult {
    use legion_contracts::workflow_board::{
        WorkflowDecisionDelegationAction, WorkflowDelegatedDecisionInput,
    };
    use legion_persistence::workflow_board_repo::decision_delegation::{
        DecisionPrincipal, DelegatedDecision,
    };
    use serde_json::json;

    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let card = board.create_card(&serde_json::from_value(json!({
        "projectId":"proj-board-1","title":"Choose storage","brief":"Plan shared trips",
        "sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"guided"
    }))?)?;
    let card_id = card.summary.card_id;
    let initial = board
        .explore_step(&serde_json::from_value(json!({
            "cardId":card_id,"expectedRevision":card.summary.revision,"action":"step"
        }))?)
        .await?;
    let decision_id = initial.decisions[0].id.clone();
    let advice = board
        .explore_step(&serde_json::from_value(json!({
            "cardId":card_id,"expectedRevision":initial.revision,
            "answers":[{"decisionId":decision_id,"action":"recommend","answer":"SQLite"}]
        }))?)
        .await?;
    assert!(advice.pending_round_prompt);
    assert!(advice.decisions[0].answer.is_none());
    {
        let conn = orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock poisoned")?;
        conn.execute(
            "INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,
                 provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
             VALUES('delegation-run',?1,'spec',1,'delegation-launch','running',?2,'provider','model','full-access',
                 'default',?3,'delegation-thread','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z')",
            rusqlite::params![card_id.as_str(), advice.revision, json!({"type":"root"}).to_string()],
        )?;
        conn.execute_batch(
            "INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES
                ('owner-session','owner','[]','browser','2026-01-01T00:00:00Z','2099-01-01T00:00:00Z'),
                ('agent-session','mcp-oauth','[]','mcp','2026-01-01T00:00:00Z','2099-01-01T00:00:00Z');",
        )?;
    }
    let grant = board.manage_decision_delegation(
        &WorkflowDecisionDelegationAction::Grant {
            card_id: card_id.clone(),
            decision_id: decision_id.clone(),
            expected_revision: advice.revision,
            expected_recommendation: "SQLite".into(),
            stage_run_id: "delegation-run".into(),
            grantee_session_id: "agent-session".into(),
            expires_at: None,
        },
        DecisionPrincipal {
            subject: "owner",
            session: "owner-session",
        },
    )?;
    let request = WorkflowDelegatedDecisionInput {
        grant_id: grant.grant_id,
        grant_version: grant.grant_version,
    };
    let result = board
        .apply_delegated_decision(
            card_id,
            advice.revision,
            DelegatedDecision {
                request: &request,
                agent: DecisionPrincipal {
                    subject: "mcp-oauth",
                    session: "agent-session",
                },
                stage_run_id: "delegation-run",
                thread_id: "delegation-thread",
            },
        )
        .await?;
    let resolved = result
        .decisions
        .iter()
        .find(|item| item.id == decision_id)
        .ok_or("resolved decision")?;
    assert_eq!(resolved.answer.as_deref(), Some("SQLite"));
    assert_eq!(result.revision, advice.revision + 1);
    let conn = orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "database lock poisoned")?;
    assert_eq!(
        conn.query_row(
            "SELECT consumed_by_session_id FROM workflow_board_decision_delegations WHERE grant_id=?1",
            [&request.grant_id], |row| row.get::<_, String>(0)
        )?,
        "agent-session"
    );
    Ok(())
}

#[tokio::test]
async fn maintenance_asks_for_missing_verification_without_general_discovery() -> TestResult {
    let (_tmp, _orch, board, _) = setup_m2_board()?;
    for (brief, expected_questions) in [
        (
            "Reproduce by reopening a saved plan. Expected: selections persist. AC-1: reopen and check selections.",
            0,
        ),
        ("Keep selections when reopening a saved plan.", 1),
    ] {
        let card = board.create_card(&serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
            "title": "Preserve selections",
            "brief": brief,
            "sourceType": "codebase",
            "intakeGoal": "maintenance",
            "assistanceMode": "guided"
        }))?)?;
        assert_eq!(card.spec.intake_goal, Some(WorkflowBoardIntakeGoal::Change));
        assert_eq!(card.spec.maintenance_intake, Some(true));
        let intake = card
            .spec
            .intake_analysis
            .ok_or("missing maintenance intake")?;
        assert_eq!(intake.missing_decisions.len(), expected_questions);
        let exploration = board
            .explore_step(&WorkflowBoardExploreStepInput {
                card_id: card.summary.card_id,
                expected_revision: card.summary.revision,
                action: Some(WorkflowBoardExploreStepAction::Step),
                continue_round: None,
                answers: None,
            })
            .await?;
        assert_eq!(exploration.decisions.len(), expected_questions);
    }
    Ok(())
}

#[tokio::test]
async fn greenfield_and_audit_seed_questions_from_current_scope() -> TestResult {
    let (_tmp, _orch, board, _) = setup_m2_board()?;
    let create = |goal: &str, brief: &str| -> Result<_, Box<dyn std::error::Error>> {
        Ok(
            board.create_card(&serde_json::from_value(serde_json::json!({
                "projectId": "proj-board-1",
                "title": "Trip planning",
                "brief": brief,
                "sourceType": "idea",
                "intakeGoal": goal,
                "assistanceMode": "guided"
            }))?)?,
        )
    };
    let greenfield = create("greenfield", "Plan shared trips")?;
    let open = board
        .explore_step(&WorkflowBoardExploreStepInput {
            card_id: greenfield.summary.card_id,
            expected_revision: greenfield.summary.revision,
            action: Some(WorkflowBoardExploreStepAction::Step),
            continue_round: None,
            answers: None,
        })
        .await?;
    assert!(
        open.decisions.len() > 3,
        "all known gaps must survive the first visible batch"
    );
    assert!(
        open.decisions
            .iter()
            .any(|row| row.prompt.contains("intended users"))
    );
    assert!(
        !open
            .decisions
            .iter()
            .any(|row| row.prompt.contains("rollback"))
    );

    let recommendation = board
        .explore_step(&serde_json::from_value(serde_json::json!({
            "cardId": open.card_id,
            "expectedRevision": open.revision,
            "action": "step",
            "answers": [{ "decisionId": open.decisions[0].id, "action": "recommend" }]
        }))?)
        .await?;
    assert_eq!(recommendation.decisions[0].recommendation, None);
    assert_eq!(recommendation.decisions[0].answer, None);

    let framed = create(
        "greenfield",
        "Audience: Trip coordinators.\nOutcome: Everyone can see the itinerary.\nJourney: Publish and view an itinerary.\nRecovery: Retry the publish.\nExclusions: Payments.\nConstraints: Work offline.",
    )?;
    let card_id = framed.summary.card_id;
    let updated = board
        .update_spec(&serde_json::from_value(serde_json::json!({
            "cardId": card_id,
            "expectedRevision": framed.summary.revision,
            "acceptanceCriteria": [{ "id": "AC-1", "text": "Open the published itinerary offline" }]
        }))?)
        .await?;
    let framed_questions = board
        .explore_step(&WorkflowBoardExploreStepInput {
            card_id,
            expected_revision: updated.revision,
            action: Some(WorkflowBoardExploreStepAction::Step),
            continue_round: None,
            answers: None,
        })
        .await?;
    assert_eq!(framed_questions.decisions.as_slice(), &[]);

    let audit = create("audit", "Scope: Review the retention of archived trips")?;
    let audit_questions = board
        .explore_step(&WorkflowBoardExploreStepInput {
            card_id: audit.summary.card_id,
            expected_revision: audit.summary.revision,
            action: Some(WorkflowBoardExploreStepAction::Step),
            continue_round: None,
            answers: None,
        })
        .await?;
    assert_eq!(audit_questions.decisions.len(), 1);
    assert!(audit_questions.decisions[0].prompt.contains("evidence"));
    Ok(())
}

#[tokio::test]
async fn m2_intake_explore_wireframes_and_challenge_flow_work() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    fs::create_dir_all(repo_dir.join("docs"))?;
    fs::write(
        repo_dir.join("docs/input.md"),
        "# Imported Brief\n\n- AC-01: Brief import tracks file digest\n- AC-02: Plan tasks stay disjoint\n",
    )?;
    fs::write(
        repo_dir.join("package.json"),
        r#"{"name":"existing-app","scripts":{"test":"node --test","build":"node build.js"}}"#,
    )?;

    assert_git_brief_path_refused(&board)?;

    let created = board.create_card(&WorkflowBoardCreateCardInput {
        project_id: ProjectId::new("proj-board-1")?,
        title: "M2 Feature Card".to_owned(),
        brief: None,
        brief_path: Some("docs/input.md".to_owned()),
        input_paths: Some(vec!["README.md".to_owned()]),
        intake_goal: Some(WorkflowBoardIntakeGoal::Change),
        wireframes_enabled: Some(true),
        wireframes_index: PatchValue::Absent,
        source_type: Some(WorkflowBoardSpecSourceType::Codebase),
        assistance_mode: Some(WorkflowBoardAssistanceMode::Guided),
        workspace_strategy: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
    })?;
    let cid = created.summary.card_id.clone();
    assert!(created.spec.brief_digest.is_some());
    assert_eq!(created.spec.source_input_digests.len(), 2);
    assert_observed_package_manifest(created.spec.intake_analysis.as_ref())?;
    assert_eq!(
        created.wireframes_index.as_deref(),
        Some("wireframes/index.html")
    );
    assert!(created.wireframes_digest.is_some());

    let updated_spec = board
        .update_spec(&WorkflowBoardUpdateSpecInput {
            preparation_obligations: None,
            brownfield_context: None,
            card_id: cid.clone(),
            expected_revision: created.summary.revision,
            title: None,
            brief: Some("Complete brownfield specification".to_owned()),
            intake_goal: None,
            input_paths: None,
            acceptance_criteria: Some(vec![
                WorkflowBoardAcceptanceCriterion {
                    kind: None,
                    priority: None,
                    not_applicable_when: None,
                    id: "AC-01".to_owned(),
                    text: "Digest".to_owned(),
                },
                WorkflowBoardAcceptanceCriterion {
                    kind: None,
                    priority: None,
                    not_applicable_when: None,
                    id: "AC-02".to_owned(),
                    text: "Disjoint".to_owned(),
                },
            ]),
            constraints: Some(vec!["Zero auto-commits".to_owned()]),
            source_refs: Some(vec!["README.md".to_owned()]),
            wireframes_index: PatchValue::Absent,
        })
        .await?;

    let exp_rev = Box::pin(run_explore_pause_resume(
        &board,
        &cid,
        updated_spec.revision,
    ))
    .await?;
    let ch_rev = Box::pin(run_challenge_synthesis(&board, &cid, exp_rev)).await?;
    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: cid,
                expected_revision: ch_rev,
                expected_digest: updated_spec.spec_digest,
            },
            "client",
        )
        .await?;
    assert_valid_spec_approval(approved.spec_approval.status);
    Ok(())
}

fn assert_valid_spec_approval(status: WorkflowBoardApprovalStatus) {
    assert_eq!(status, WorkflowBoardApprovalStatus::Valid);
}

fn assert_git_brief_path_refused(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
) -> TestResult {
    let error = board
        .create_card(&WorkflowBoardCreateCardInput {
            project_id: ProjectId::new("proj-board-1")?,
            title: "Bad Git Path".to_owned(),
            brief: Some("Should fail".to_owned()),
            brief_path: Some(".git/config".to_owned()),
            input_paths: None,
            intake_goal: None,
            wireframes_enabled: None,
            wireframes_index: PatchValue::Absent,
            source_type: Some(WorkflowBoardSpecSourceType::File),
            assistance_mode: Some(WorkflowBoardAssistanceMode::Guided),
            workspace_strategy: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
        })
        .expect_err("must reject .git briefPath");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InvalidArtifactKey
    );
    Ok(())
}

fn assert_observed_package_manifest(
    analysis: Option<&legion_contracts::workflow_board::WorkflowBoardSpecIntakeAnalysis>,
) -> TestResult {
    let analysis = analysis.ok_or("missing intake analysis")?;
    let manifest = analysis
        .observed_sources
        .iter()
        .find(|source| source.path == "package.json")
        .ok_or("missing observed package manifest")?;
    assert_eq!(manifest.entry_points, ["build", "test"]);
    assert!(manifest.digest.starts_with("sha256:"));
    assert_ne!(analysis.unexamined_scope.as_slice(), &[] as &[String]);
    Ok(())
}

#[tokio::test]
async fn m2_non_ui_wireframes_skip_manual_fallback_and_start_spec_stage() -> TestResult {
    let (_tmp, orch, board, _repo_str) = setup_m2_board()?;
    let created = board.create_card(&WorkflowBoardCreateCardInput {
        project_id: ProjectId::new("proj-board-1")?,
        title: "Non-UI Direct Card".to_owned(),
        brief: Some("Pure backend refactor".to_owned()),
        brief_path: None,
        input_paths: None,
        intake_goal: Some(WorkflowBoardIntakeGoal::Audit),
        wireframes_enabled: Some(false),
        wireframes_index: PatchValue::Null,
        source_type: Some(WorkflowBoardSpecSourceType::Idea),
        assistance_mode: Some(WorkflowBoardAssistanceMode::Direct),
        workspace_strategy: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
    })?;
    let cid = created.summary.card_id.clone();
    assert_eq!(created.wireframes_index, None);

    let fallback = board
        .challenge_step(&WorkflowBoardChallengeStepInput {
            card_id: cid.clone(),
            expected_revision: created.summary.revision,
            action: WorkflowBoardChallengeStepAction::ManualFallback,
            concerns: None,
            acknowledgement_token: Some("I acknowledge".to_owned()),
            unresolved_concern_ids: Some(Vec::new()),
            answers: Some(WorkflowBoardChallengeStepAnswers::Strings(vec![
                "Risk 1 accepted".to_owned(),
                "Verification by test suite".to_owned(),
                "Rollback via git revert".to_owned(),
            ])),
            approved: None,
        })
        .await?;
    assert_eq!(
        fallback.challenge_receipt.status,
        WorkflowBoardChallengeStatus::ManualFallback
    );

    let spec_started = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: fallback.revision,
            stage: WorkflowBoardStageRunStage::Spec,
            task_id: None,
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: Some(RuntimeMode::ApprovalRequired),
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    assert_eq!(spec_started.stage, WorkflowBoardStageRunStage::Spec);
    assert!(!spec_started.resumed);
    for (status, stage) in [
        ("paused", "spec"),
        ("completed", "ship"),
        ("shipped", "ship"),
    ] {
        {
            let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
            conn.execute(
                "UPDATE workflow_board_cards SET status=?2,stage=?3 WHERE card_id=?1",
                rusqlite::params![cid.as_str(), status, stage],
            )?;
        }
        let request = serde_json::from_value(serde_json::json!({
            "cardId":cid,"expectedRevision":spec_started.revision,"stage":"spec",
            "stableLaunchKey":format!("lifecycle-{status}-{stage}"),"modelSelection":replay_model(),
            "runtimeMode":"approval-required","interactionMode":"default","workspaceStrategy":{"type":"root"}
        }))?;
        let error = board
            .start_stage(&request)
            .await
            .expect_err("authoring needs explicit resume or return");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::InvalidStageTransition
        );
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute(
            "UPDATE workflow_board_cards SET status='active',stage='spec' WHERE card_id=?1",
            [cid.as_str()],
        )?;
        conn.execute("UPDATE workflow_board_stage_runs SET status='completed',ended_at='2026-12-12T00:00:00Z' WHERE id=?1", [spec_started.stage_run_id.as_str()])?;
    }
    let key: String = orch.sink().db().lock().map_err(|_| "db lock")?.query_row(
        "SELECT stable_launch_key FROM workflow_board_stage_runs WHERE id=?1",
        [spec_started.stage_run_id.as_str()],
        |row| row.get(0),
    )?;
    let error = board.start_stage(&serde_json::from_value(serde_json::json!({
        "cardId":cid,"expectedRevision":spec_started.revision,"stage":"spec",
        "stableLaunchKey":key,"modelSelection":replay_model(),
        "runtimeMode":"approval-required","interactionMode":"default","workspaceStrategy":{"type":"root"}
    }))?).await.expect_err("ended keys must not reopen their stage attempt");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    let status: String = orch.sink().db().lock().map_err(|_| "db lock")?.query_row(
        "SELECT status FROM workflow_board_stage_runs WHERE id=?1",
        [spec_started.stage_run_id.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(status, "completed");
    Ok(())
}

fn assert_partial_metadata(
    partial: &legion_contracts::workflow_board::WorkflowBoardChallengeStepResult,
) {
    assert_eq!(partial.concerns.len(), 2);
    assert_eq!(partial.concerns[0].summary, "Original summary 1");
    assert_eq!(
        partial.concerns[0].why_matters.as_deref(),
        Some("Matters 1")
    );
    assert_eq!(partial.concerns[0].evidence.as_deref(), Some("README.md"));
    assert_eq!(partial.concerns[0].assumption.as_deref(), Some("Assume 1"));
    assert_eq!(
        partial.concerns[0].answer.as_deref(),
        Some("Human answer 1")
    );
    assert_eq!(partial.concerns[1].id, "CON-2");
    assert_eq!(partial.concerns[1].summary, "Original summary 2");
    assert_eq!(
        partial.concerns[1].disposition,
        WorkflowBoardChallengeDisposition::Unresolved
    );
    assert_eq!(
        partial.challenge_receipt.status,
        WorkflowBoardChallengeStatus::InProgress
    );
}

async fn assert_partial_gates(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    rev: u64,
) {
    let unknown_err = ch_step_req(
        board,
        cid,
        rev,
        WorkflowBoardChallengeStepAction::Resolve,
        None,
        Some(WorkflowBoardChallengeStepAnswers::Responses(vec![
            WorkflowBoardChallengeConcernResponse {
                concern_id: "CON-999".to_owned(),
                disposition: WorkflowBoardChallengeDisposition::Accept,
                response: None,
                reason: None,
            },
        ])),
    )
    .await
    .expect_err("unknown concernId must fail");
    assert_eq!(
        unknown_err.code,
        WorkflowBoardRequestErrorCode::InvalidInput
    );

    let complete_err = ch_step_req(
        board,
        cid,
        rev,
        WorkflowBoardChallengeStepAction::Complete,
        None,
        None,
    )
    .await
    .expect_err("omitted CON-2 must block complete");
    assert_eq!(
        complete_err.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );

    assert_challenge_approval_blocked(board, cid, rev).await;
}

async fn assert_challenge_approval_blocked(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    cid: &legion_contracts::ids::WorkflowCardId,
    rev: u64,
) {
    let approve_err = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: cid.clone(),
                expected_revision: rev,
                expected_digest: None,
            },
            "client",
        )
        .await
        .expect_err("an unanswered concern must block approveSpec");
    assert_eq!(
        approve_err.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );
}

#[tokio::test]
async fn m2_challenge_partial_responses_preserve_metadata_and_unresolved_concerns() -> TestResult {
    let (tmp, orchestrator, board, _repo_str) = setup_m2_board()?;
    let created = board.create_card(&WorkflowBoardCreateCardInput {
        project_id: ProjectId::new("proj-board-1")?,
        title: "Partial Challenge Responses".to_owned(),
        brief: Some("Verify challenge responses merge cleanly".to_owned()),
        brief_path: None,
        input_paths: None,
        intake_goal: None,
        wireframes_enabled: Some(false),
        wireframes_index: PatchValue::Null,
        source_type: Some(WorkflowBoardSpecSourceType::Idea),
        assistance_mode: Some(WorkflowBoardAssistanceMode::Direct),
        workspace_strategy: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
    })?;
    let cid = created.summary.card_id.clone();
    let updated = board
        .update_spec(&serde_json::from_value(serde_json::json!({
            "cardId": cid,
            "expectedRevision": created.summary.revision,
            "acceptanceCriteria": [{ "id": "AC-1", "text": "Retain the human decision during synthesis" }]
        }))?)
        .await?;
    let started = ch_step_req(
        &board,
        &cid,
        updated.revision,
        WorkflowBoardChallengeStepAction::Start,
        Some(vec![
            concern(
                "CON-1",
                "Original summary 1",
                Some("Matters 1"),
                Some("README.md"),
                Some("Assume 1"),
                WorkflowBoardChallengeDisposition::Unresolved,
                None,
            ),
            concern(
                "CON-2",
                "Original summary 2",
                Some("Matters 2"),
                None,
                None,
                WorkflowBoardChallengeDisposition::Unresolved,
                None,
            ),
        ]),
        None,
    )
    .await?;

    let partial = ch_step_req(
        &board,
        &cid,
        started.revision,
        WorkflowBoardChallengeStepAction::Resolve,
        None,
        Some(WorkflowBoardChallengeStepAnswers::Responses(vec![
            WorkflowBoardChallengeConcernResponse {
                concern_id: "CON-1".to_owned(),
                disposition: WorkflowBoardChallengeDisposition::Answer,
                response: Some("Human answer 1".to_owned()),
                reason: None,
            },
        ])),
    )
    .await?;
    assert_partial_metadata(&partial);
    assert_partial_gates(&board, &cid, partial.revision).await;
    let synthesized_revision = Box::pin(assert_synthesis_budget_holds(
        &board,
        &cid,
        partial.revision,
    ))
    .await?;
    {
        let connection = orchestrator.sink().db().lock().map_err(|_| "lock")?;
        assert_eq!(
            connection.execute(
                "UPDATE workflow_board_challenges SET status = 'synthesized' WHERE card_id = ?1",
                [cid.as_str()],
            )?,
            1
        );
    }
    drop(board);
    drop(orchestrator);
    Box::pin(assert_legacy_synthesis_remains_open(
        tmp.path(),
        &cid,
        synthesized_revision,
    ))
    .await
}

async fn assert_synthesis_budget_holds(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card_id: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> Result<u64, Box<dyn std::error::Error>> {
    let synthesized = ch_step_req(
        board,
        card_id,
        revision,
        WorkflowBoardChallengeStepAction::Synthesize,
        None,
        None,
    )
    .await?;
    assert_challenge_approval_blocked(board, card_id, synthesized.revision).await;
    assert_partial_metadata(&synthesized);
    assert_eq!(synthesized.challenge_receipt.synthesis_count, 1);
    assert_eq!(
        synthesized.challenge_receipt.diff_summary.as_deref(),
        Some("Synthesized 2 concern(s) preserving verbatim operator answers.")
    );
    let exhausted = ch_step_req(
        board,
        card_id,
        synthesized.revision,
        WorkflowBoardChallengeStepAction::Synthesize,
        None,
        None,
    )
    .await
    .expect_err("the synthesis budget must stop further attempts");
    assert_eq!(
        exhausted.code,
        WorkflowBoardRequestErrorCode::ChallengeUnresolved
    );
    Ok(synthesized.revision)
}

async fn assert_legacy_synthesis_remains_open(
    state_dir: &Path,
    card_id: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    let (_orchestrator, board) = reopen_m2_board(state_dir)?;
    let restored = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: Some(ProjectId::new("proj-board-1")?),
    })?;
    let challenge = restored.challenge_receipt.ok_or("missing challenge")?;
    assert_eq!(challenge.status, WorkflowBoardChallengeStatus::InProgress);
    assert_eq!(challenge.synthesis_count, 1);
    assert_eq!(
        challenge.concerns[0].answer.as_deref(),
        Some("Human answer 1")
    );
    assert_eq!(
        challenge.concerns[1].disposition,
        WorkflowBoardChallengeDisposition::Unresolved
    );
    assert_eq!(restored.summary.revision, revision);
    assert!(restored.spec_approval.is_none());
    assert_challenge_approval_blocked(&board, card_id, revision).await;
    let resolved = ch_step_req(
        &board,
        card_id,
        revision,
        WorkflowBoardChallengeStepAction::Resolve,
        None,
        Some(WorkflowBoardChallengeStepAnswers::Responses(vec![
            WorkflowBoardChallengeConcernResponse {
                concern_id: "CON-2".to_owned(),
                disposition: WorkflowBoardChallengeDisposition::Answer,
                response: Some("The operator confirmed the remaining concern".to_owned()),
                reason: None,
            },
        ])),
    )
    .await?;
    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: card_id.clone(),
                expected_revision: resolved.revision,
                expected_digest: restored.spec.spec_digest,
            },
            "client",
        )
        .await?;
    assert_valid_spec_approval(approved.spec_approval.status);
    Ok(())
}
