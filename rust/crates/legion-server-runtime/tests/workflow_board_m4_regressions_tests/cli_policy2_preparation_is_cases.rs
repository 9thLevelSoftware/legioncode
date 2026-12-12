use super::*;

#[test]
fn cli_policy2_preparation_is_discovered_digest_bound_and_selection_is_explicit() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    let prep_dir = cli_dir.join("workflow/spec-t3-code");
    fs::create_dir_all(&prep_dir)?;
    let prep_path = prep_dir.join("preparation.yaml");
    let preparation = policy2_preparation_fixture();
    fs::write(&prep_path, preparation)?;

    let project_id = ProjectId::new("proj-board-1")?;
    let preview_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": project_id,
            "specId": "spec-t3-code",
        }))?;
    let preview = board.preview_cli_import(&preview_input)?;
    let preview_value = serde_json::to_value(preview)?;
    let source_digest = preview_value["sourceDigest"]
        .as_str()
        .ok_or("preview is missing sourceDigest")?;
    assert_policy2_preparation_preview(&preview_value, preparation)?;
    let proposal =
        &preview_value["specManifest"][0]["preparationReview"]["nativePreparationProposal"];
    assert_eq!(proposal["source"]["specId"], "spec-t3-code");
    assert_eq!(proposal["source"]["predecessorSpecId"], "spec-initial");
    assert_eq!(proposal["requiresNativeApproval"], true);
    assert_eq!(
        proposal["specPreparationObligations"]["stageDecisions"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        proposal["specPreparationObligations"]["specArtifacts"][0]["fields"]["goal"],
        "Preserve scheduling"
    );
    assert_eq!(
        proposal["planPreparationArtifacts"][0]["stage"],
        "architecture"
    );
    assert_eq!(proposal["specReadiness"]["ready"], false);
    assert_eq!(proposal["planReadiness"]["ready"], false);

    assert_policy2_preparation_revalidation(&board, &prep_path, preparation, source_digest)?;
    assert_policy2_invalid_preparation(
        &board,
        &preview_input,
        &prep_path,
        preparation,
        source_digest,
    )?;

    let second_spec = cli_dir.join("specs/spec-another");
    fs::create_dir_all(&second_spec)?;
    fs::write(
        second_spec.join("SPEC.md"),
        "---\ntitle: Another spec\n---\nSecond product change.\n",
    )?;
    for rel in [
        "workflow/execution.yaml",
        "workflow/spec-approval.yaml",
        "workflow/plan-approval.yaml",
    ] {
        let _ = fs::remove_file(cli_dir.join(rel));
    }
    let ambiguous_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
        }))?;
    let ambiguous_err = board
        .preview_cli_import(&ambiguous_input)
        .expect_err("multi-spec sources require explicit selection");
    assert_eq!(
        ambiguous_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(ambiguous_err.message.contains("spec-t3-code"));
    assert!(ambiguous_err.message.contains("spec-another"));
    assert_eq!(
        ambiguous_err.available_spec_ids.as_deref(),
        Some(&["spec-another".to_owned(), "spec-t3-code".to_owned()][..])
    );

    let selected_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
            "specId": "spec-another",
        }))?;
    let selected = board.preview_cli_import(&selected_input)?;
    let selected_value = serde_json::to_value(selected)?;
    assert_eq!(selected_value["specId"], "spec-another");
    assert_eq!(
        selected_value["specManifest"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(
        selected_value["specManifest"]
            .as_array()
            .expect("manifest")
            .iter()
            .all(|entry| entry.get("preparationReview").is_none())
    );
    Ok(())
}

#[tokio::test]
async fn start_stage_execute_enforces_occ_preconditions_before_policy_ack_and_syncs_disk()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli = copy_fixture_cli(repo_path)?;
    let config = cli.join("config.yaml");
    fs::write(
        &config,
        fs::read_to_string(&config)?.replace("requireHardened: true", "requireHardened: false"),
    )?;
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    let card_id = applied.card_id.clone();

    let paused = board
        .pause_card(&WorkflowBoardPauseCardInput {
            card_id: card_id.clone(),
            expected_revision: 1,
            reason: Some("Paused before execute".to_owned()),
        })
        .await?;
    assert_eq!(paused.revision, 2);
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        2,
        None,
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        2,
    )
    .await?;

    let resumed = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: card_id.clone(),
            expected_revision: 2,
            reconcile_interrupted: None,
            note: None,
        })
        .await?;
    assert_eq!(resumed.revision, 3);
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        1,
        None,
        WorkflowBoardRequestErrorCode::RevisionConflict,
        3,
    )
    .await?;
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        3,
        Some(vec!["sandbox.requireHardened".to_owned()]),
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        3,
    )
    .await?;

    let tsk2_err = board
        .start_stage(&execute_input(&card_id, 3, Some(true), None))
        .await
        .expect_err("TSK-0002 blocked must surface");
    assert_eq!(
        tsk2_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(tsk2_err.message.contains("TSK-0002"));

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let disk_card: Value = serde_json::from_str(&fs::read_to_string(card_dir.join("card.json"))?)?;
    assert_eq!(disk_card["revision"], 4);
    assert!(
        disk_card["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .all(|p| p["status"] == "acknowledged")
    );
    let disk_prov: Value = serde_json::from_str(&fs::read_to_string(
        card_dir.join("import-provenance.json"),
    )?)?;
    assert!(
        disk_prov["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .all(|p| p["status"] == "acknowledged")
    );
    Ok(())
}

#[tokio::test]
async fn cli_import_case_a_b_c_and_accepted_decisions() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    let project_id = ProjectId::new("proj-board-1")?;

    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    let card_id = applied.card_id.clone();

    let exploration = applied.card.exploration.as_ref().expect("exploration");
    assert_eq!(exploration.unresolved_ids, Vec::<String>::new());
    assert_eq!(exploration.decisions.len(), 8);
    assert!(
        exploration
            .decisions
            .iter()
            .all(|d| d.status == WorkflowBoardExplorationDecisionStatus::Resolved)
    );
    assert_eq!(
        applied
            .card
            .checks
            .iter()
            .filter(|c| c.id.starts_with("chk-tsk-0008"))
            .count(),
        3
    );

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let spec_t1 = fs::read(card_dir.join("spec.md"))?;
    let design_t1 = fs::read(card_dir.join("design.md"))?;
    let plan_t1 = fs::read(card_dir.join("plan.md"))?;
    std::thread::sleep(std::time::Duration::from_millis(5));

    let case_a_ack = board.apply_cli_import(&apply_input(&project_id, None, Some(true)))?;
    assert!(!case_a_ack.created);
    assert_eq!(case_a_ack.revision, 2);
    assert_eq!(fs::read(card_dir.join("spec.md"))?, spec_t1);
    assert_eq!(fs::read(card_dir.join("design.md"))?, design_t1);
    assert_eq!(fs::read(card_dir.join("plan.md"))?, plan_t1);
    let disk_card_a: Value =
        serde_json::from_str(&fs::read_to_string(card_dir.join("card.json"))?)?;
    assert_eq!(
        Some(sha256_prefixed(&spec_t1).as_str()),
        case_a_ack.card.spec.spec_digest.as_deref()
    );
    assert_eq!(
        sha256_prefixed(&design_t1),
        disk_card_a["designDigest"].as_str().unwrap_or("")
    );
    assert_eq!(
        sha256_prefixed(&plan_t1),
        disk_card_a["planDigest"].as_str().unwrap_or("")
    );
    let disk_prov: Value = serde_json::from_str(&fs::read_to_string(
        card_dir.join("import-provenance.json"),
    )?)?;
    assert!(
        disk_prov["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .filter(|p| p["blocksExecution"] == true)
            .all(|p| p["status"] == "acknowledged")
    );

    fs::write(
        cli_dir.join("assumptions/ASM-0019.md"),
        "---\nid: ASM-0019\n---\nExtra assumption\n",
    )?;
    let refresh = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    })?;
    assert!(refresh.can_apply);
    let refreshing = refresh.reconciliation.ok_or("refresh reconciliation")?;
    assert!(!refreshing.native_owned && refreshing.source_changed);
    let case_b = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    assert_eq!(case_b.revision, 3);
    assert!(
        case_b
            .unsupported_policies
            .iter()
            .filter(|p| p.blocks_execution)
            .all(|p| p.status == WorkflowBoardCliImportPolicyStatus::Acknowledged)
    );

    assert_native_import_refusal(&orch, &board, &project_id, &cli_dir, &case_b).await?;
    Ok(())
}

#[tokio::test]
async fn cli_import_scanner_fallbacks_and_edge_cases() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let project_id = ProjectId::new("proj-board-1")?;
    let alt_dir = repo_path.join(".legion-cli-alt");
    fs::create_dir_all(alt_dir.join("specs/spec-alt"))?;
    fs::create_dir_all(alt_dir.join("plans"))?;
    fs::create_dir_all(alt_dir.join("tasks"))?;
    fs::write(
        alt_dir.join("specs/spec-alt/prd.md"),
        "---\ntitle: Alt Spec\n---\nFallback PRD brief\n",
    )?;
    fs::write(alt_dir.join("plans/spec-alt.md"), "Fallback plan design\n")?;
    fs::write(
        alt_dir.join("tasks/TSK-0001.md"),
        "---\nid: TSK-0001\ntitle: Alt Task\nstatus: todo\ncontract:\n  filesAllowed:\n    - .git/config\n    - ../escape\n    - src/lib.rs\n  verificationCommands:\n    - node -e \"console.log('a b')\"\n---\nBody\n",
    )?;
    let alt_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: Some(".legion-cli-alt".to_owned()),
        spec_id: None,
    })?;
    assert_eq!(alt_preview.spec_id, "spec-alt");
    assert_eq!(
        alt_preview.tasks[0].verification_commands,
        vec![vec![
            "node".to_owned(),
            "-e".to_owned(),
            "console.log('a b')".to_owned()
        ]]
    );
    assert!(!alt_preview.can_apply);
    let refusal = board
        .apply_cli_import(&apply_input(&project_id, Some(".legion-cli-alt"), None))
        .expect_err("invalid paths must not be silently filtered");
    assert_eq!(
        refusal.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    let task_path = alt_dir.join("tasks/TSK-0001.md");
    let raw = fs::read_to_string(&task_path)?;
    fs::write(
        task_path,
        raw.replace("    - .git/config\n    - ../escape\n", ""),
    )?;
    let alt_apply =
        board.apply_cli_import(&apply_input(&project_id, Some(".legion-cli-alt"), None))?;
    assert!(
        !alt_apply
            .card
            .spec
            .source_refs
            .iter()
            .any(|r| r.ends_with("config.yaml"))
    );
    assert_eq!(
        alt_apply.tasks[0].files_allowed,
        vec!["src/lib.rs".to_owned()]
    );

    fs::write(
        alt_dir.join("config.yaml"),
        "mcpHttpToolAllowlist: { serverA: [tool_a] }\n",
    )?;
    let map_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id,
        cli_dir: Some(".legion-cli-alt".to_owned()),
        spec_id: None,
    })?;
    assert!(
        map_preview
            .unsupported_policies
            .iter()
            .any(|p| p.key == "mcpHttpToolAllowlist" && p.blocks_execution)
    );
    Ok(())
}

#[tokio::test]
async fn spec_stage_cli_card_rejects_start_execute_preserves_digests_and_approves_spec()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    for rel in ["workflow/plan-approval.yaml", "workflow/execution.yaml"] {
        let p = cli_dir.join(rel);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    for dir in ["tasks", "plans"] {
        let p = cli_dir.join(dir);
        if p.exists() {
            fs::remove_dir_all(p)?;
        }
    }
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    assert_eq!(applied.card.summary.stage, WorkflowBoardStage::Spec);
    let card_id = applied.card_id.clone();

    assert_failed_start_preserves_state(
        &board,
        &card_id,
        1,
        None,
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        1,
    )
    .await?;

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let spec_t1 = fs::read(card_dir.join("spec.md"))?;
    let design_t1 = fs::read(card_dir.join("design.md"))?;
    let plan_t1 = fs::read(card_dir.join("plan.md"))?;
    std::thread::sleep(std::time::Duration::from_millis(5));

    let acked = board.apply_cli_import(&apply_input(&project_id, None, Some(true)))?;
    assert_eq!(acked.revision, 2);
    assert_eq!(fs::read(card_dir.join("spec.md"))?, spec_t1);
    assert_eq!(fs::read(card_dir.join("design.md"))?, design_t1);
    assert_eq!(fs::read(card_dir.join("plan.md"))?, plan_t1);

    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id,
                expected_revision: 2,
                expected_digest: acked.card.spec.spec_digest.clone(),
            },
            "client",
        )
        .await?;
    assert_eq!(approved.revision, 3);
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Plan);
    Ok(())
}
