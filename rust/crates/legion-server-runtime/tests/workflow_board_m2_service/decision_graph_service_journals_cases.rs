use super::*;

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
