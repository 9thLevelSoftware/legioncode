use super::*;

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies authoring launch and rejected lifecycle states on one card"
)]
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
