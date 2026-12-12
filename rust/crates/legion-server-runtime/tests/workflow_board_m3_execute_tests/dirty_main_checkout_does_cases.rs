use super::*;

#[tokio::test]
async fn dirty_main_checkout_does_not_cause_false_contract_conflict_on_new_worktree() -> TestResult
{
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    // Dirty and untracked files in main project checkout before card launches Worktree.
    fs::write(repo_dir.join("README.md"), "# Dirty main checkout\n")?;
    fs::write(repo_dir.join("untracked_main.tmp"), "ignore me\n")?;

    let acs = vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: WorkflowBoardEvidenceMethod::Manual,
        check_ids: None,
        command: None,
        procedure: Some("Verify clean worktree".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Worktree {
            base_ref: "HEAD".to_owned(),
            branch: None,
            start_from_origin: None,
            repositories: None,
        }),
        vec![m3_task("TSK-1", vec!["src/a.txt"], vec![], &[])],
        Vec::new(),
        acs,
    ))
    .await?;

    let started = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: cid.clone(),
            expected_revision: rev,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: Some("TSK-1".to_owned()),
            stable_launch_key: None,
            model_selection: None,
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await?;
    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    let wt_path = detail
        .stage_runs
        .iter()
        .find(|sr| sr.id == started.stage_run_id)
        .and_then(|sr| sr.worktree_path.clone())
        .ok_or("missing worktree_path")?;
    let brief = board.get_artifact(&WorkflowBoardGetArtifactInput {
        card_id: cid.clone(),
        key: Some("execute-brief.md".to_owned()),
        kind: None,
    })?;
    assert!(
        brief.content.contains(&wt_path),
        "execute-brief.md must record materialized worktree path `{wt_path}`"
    );

    let wt_dir = Path::new(&wt_path);
    fs::create_dir_all(wt_dir.join("src"))?;
    fs::write(wt_dir.join("src/a.txt"), "clean worktree edit\n")?;
    let completed = board
        .complete_task_from_stage(
            cid.as_str(),
            started.stage_run_id.as_str(),
            "TSK-1",
            "completed",
            None,
        )
        .await?;
    assert_eq!(
        completed
            .file_contract_reports
            .iter()
            .find(|r| r.task_id == "TSK-1")
            .map(|r| r.status),
        Some(WorkflowBoardFileContractStatus::Clean)
    );
    Ok(())
}
