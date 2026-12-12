use super::*;

#[tokio::test]
async fn planned_check_captures_empty_gitlink_but_refuses_populated_submodule() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "chk-gitlink".to_owned(),
            argv: vec![
                "node".to_owned(),
                "-e".to_owned(),
                "console.log('verified')".to_owned(),
            ],
            criterion_id: Some("AC-01".to_owned()),
            description: None,
        }],
        vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-01".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["chk-gitlink".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
    ))
    .await?;
    let gitlink = repo_dir.join(".repos/placeholder");
    fs::create_dir_all(&gitlink)?;
    let output = std::process::Command::new("git")
        .current_dir(repo_dir)
        .args([
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,.repos/placeholder",
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let first = board
        .run_planned_check(cid.as_str(), "chk-gitlink", Some(rev))
        .await?;
    let receipt = first
        .check_receipts
        .iter()
        .find(|receipt| receipt.check_id == "chk-gitlink")
        .ok_or("missing receipt")?;
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    fs::write(gitlink.join("source.rs"), "pub fn populated() {}")?;
    let error = board
        .run_planned_check(cid.as_str(), "chk-gitlink", Some(first.summary.revision))
        .await
        .expect_err("a populated submodule must remain explicitly unsupported");
    assert_eq!(
        serde_json::to_value(error.code)?,
        "input_capture_incomplete"
    );
    assert!(error.message.contains(".repos/placeholder"));
    assert!(error.message.contains("nonempty"));
    Ok(())
}
