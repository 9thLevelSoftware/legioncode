use super::*;

#[tokio::test]
async fn turn_observer_catches_up_post_claim_and_hardens_review_settlement() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(Arc::clone(&orch)),
        OutboxWorkerOptions {
            worker_id: "m3-obs-test".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Manual check".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        Vec::new(),
        acs,
    ))
    .await?;

    let rev = Box::pin(assert_post_claim_execute_catchup(
        repo_dir, &orch, &board, &worker, &cid, rev,
    ))
    .await?;
    let rev = Box::pin(assert_plain_prose_review_fails(
        &board, &worker, repo_dir, &cid, rev,
    ))
    .await?;
    Box::pin(assert_structured_json_review_normalizes(
        repo_dir, &orch, &board, &worker, &cid, rev,
    ))
    .await
}

#[tokio::test]
async fn deliverable_stale_clears_to_clean_on_reauthor_and_reapprove() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Manual check".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        Vec::new(),
        acs,
    ))
    .await?;

    // Externally edit plan.md -> get_card_detail detects deliverable_stale.
    let card_dir = repo_dir.join(".legion/workflows").join(cid.as_str());
    let plan_path = card_dir.join("plan.md");
    let original_plan = fs::read(&plan_path)?;
    fs::write(&plan_path, "# Externally edited plan\n")?;
    let stale = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(stale.summary.has_unreconciled_edits, Some(true));
    assert_eq!(stale.summary.revision, rev);

    let update = WorkflowBoardUpdatePlanInput {
        required_preventive_controls: None,
        exclusive_resources: None,
        immutable_check_candidates: None,
        preparation_artifacts: None,
        acceptance_method_catalog: None,
        card_id: cid.clone(),
        expected_revision: stale.summary.revision,
        lenses: None,
        alternatives: None,
        selected_alternative_id: PatchValue::Absent,
        selection_rationale: None,
        revise_alternatives_feedback: None,
        strategy: None,
        strategy_rationale: Some("Re-authored after external edit".to_owned()),
        strategy_metadata: None,
        granularity: None,
        tasks: None,
        checks: None,
        ac_mappings: None,
    };
    Box::pin(reauthor_external_plan(
        &board,
        &update,
        &plan_path,
        &original_plan,
    ))
    .await?;

    // Externally edit spec.md -> update_spec + approve_spec clears deliverable_stale too.
    let spec_path = card_dir.join("spec.md");
    let original_spec = fs::read(&spec_path)?;
    fs::write(&spec_path, "# Externally edited spec\n")?;
    let spec_stale = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(spec_stale.summary.has_unreconciled_edits, Some(true));
    fs::rename(&spec_path, card_dir.join("external-spec-backup.md"))?;
    fs::write(&spec_path, original_spec)?;
    let spec_saved = board
        .update_spec(&WorkflowBoardUpdateSpecInput {
            preparation_obligations: None,
            brownfield_context: None,
            card_id: cid.clone(),
            expected_revision: spec_stale.summary.revision,
            title: None,
            brief: Some("Cleanly re-saved spec".to_owned()),
            intake_goal: None,
            input_paths: None,
            acceptance_criteria: None,
            constraints: None,
            source_refs: None,
            wireframes_index: PatchValue::Absent,
        })
        .await?;
    assert_eq!(spec_saved.card.summary.has_unreconciled_edits, Some(false));
    let spec_app = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id: cid,
                expected_revision: spec_saved.revision,
                expected_digest: spec_saved.spec_digest,
            },
            "client",
        )
        .await?;
    assert_eq!(spec_app.card.summary.has_unreconciled_edits, Some(false));
    Ok(())
}
