use super::*;

#[tokio::test]
async fn immutable_candidate_check_binds_copied_input_and_refuses_mutable_fallback() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let root = Path::new(&repo);
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let _host_probe = std::net::TcpStream::connect(listener.local_addr()?)?;
    let source = format!("import errno, pathlib, socket\nprobe=socket.socket()\nprobe.settimeout(2)\nassert probe.connect_ex(('127.0.0.1', {port})) != 0, 'host network reachable'\nprobe.close()\np=pathlib.Path('/candidate/probe.py')\ntry:\n p.write_text('changed')\nexcept OSError as e:\n assert e.errno==errno.EROFS\nelse:\n raise AssertionError('writable candidate')\nassert not pathlib.Path('/mnt/d').exists()\nassert not pathlib.Path('/home/dasbl').exists()\nprint('COPIED_CHECK_OK')\n").into_bytes();
    fs::write(root.join("probe.py"), &source)?;
    let digest = legion_workflows::sha256_prefixed(&source);
    let argv = vec![
        "/usr/bin/python3".into(),
        "-I".into(),
        "/candidate/probe.py".into(),
    ];
    let (cid, revision) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("task", vec!["probe.py"], vec![], &[])],
        vec![WorkflowBoardPlannedCheck {
            owner_task_id: None,
            id: "immutable".into(),
            argv,
            criterion_id: None,
            description: None,
        }],
        vec![serde_json::from_value(serde_json::json!({"criterionId":"AC-01","method":"manual","procedure":"Observe copied candidate behavior"}))?],
    ))
    .await?;
    let updated = board.update_plan(&serde_json::from_value(serde_json::json!({"cardId":cid,"expectedRevision":revision,"requiredPreventiveControls":[{"control":"networkDenied","stage":"check","checkId":"immutable"}],"immutableCheckCandidates":[{"checkId":"immutable","path":"probe.py","digest":digest}]}))?).await?;
    let approved = board
        .approve_plan(
            &serde_json::from_value(
                serde_json::json!({"cardId":cid,"expectedRevision":updated.revision}),
            )?,
            "client",
        )
        .await?;
    let result = board
        .run_planned_check(cid.as_str(), "immutable", Some(approved.revision))
        .await;
    if !cfg!(target_os = "linux")
        || (result.is_err() && std::env::var_os("LEGION_TEST_REQUIRE_IMMUTABLE_CHECK").is_none())
    {
        assert!(
            result.is_err(),
            "unsupported host must not run a mutable fallback"
        );
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [cid.as_str()],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
        let error = result.expect_err("unavailable route must fail closed");
        assert!(error.message.contains("unavailable") || error.message.contains("unverified"));
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        let checked = result?;
        let receipt = assert_copied_receipt(&checked, &digest)?;
        let receipt_id = receipt.id.as_deref().ok_or("missing receipt")?;
        {
            let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
            let saved:String=conn.query_row("SELECT candidate_digest FROM workflow_board_immutable_check_inputs WHERE receipt_id=?1",[receipt_id],|r|r.get(0))?;
            assert_eq!(saved, digest);
            assert!(conn.execute("UPDATE workflow_board_immutable_check_inputs SET candidate_digest='changed' WHERE receipt_id=?1",[receipt_id]).is_err());
        }
        fs::write(root.join("probe.py"), b"raise SystemExit(1)\n")?;
        assert!(
            board
                .run_planned_check(cid.as_str(), "immutable", None)
                .await
                .is_err()
        );
        let after = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: cid.clone(),
            project_id: None,
        })?;
        assert_ne!(
            after.check_receipts[0].status,
            WorkflowBoardCheckStatus::Passed
        );
        fs::write(root.join("probe.py"), &source)?;
        let after_revert = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: cid.clone(),
            project_id: None,
        })?;
        assert_ne!(
            after_revert.check_receipts[0].status,
            WorkflowBoardCheckStatus::Passed,
            "reverted input cannot revive invalidated proof"
        );
    }
    Ok(())
}

#[tokio::test]
async fn acceptance_rechecks_source_capture_hidden_by_git_index_flags() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let root = Path::new(&repo_str);
    let (cid, rev) = setup_source_capture_card(&board, "node").await?;
    let checked = board
        .run_planned_check(cid.as_str(), "chk-source", Some(rev))
        .await?;
    let snapshot = checked.check_receipts[0].product_snapshot_digest.clone();
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(["update-index", "--assume-unchanged", "README.md"])
        .status()?;
    assert!(status.success());
    fs::write(
        root.join("README.md"),
        "source changed outside the index diff\n",
    )?;
    let before = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(before.check_receipts[0].product_snapshot_digest, snapshot);
    let request = WorkflowBoardApproveDeliveryInput {
        card_id: cid.clone(),
        expected_revision: checked.summary.revision,
        expected_product_snapshot_digest: snapshot,
        note: None,
    };
    board
        .approve_delivery(&request, "client")
        .await
        .expect_err("stale source cannot be accepted");
    let after = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid.clone(),
        project_id: None,
    })?;
    assert_eq!(
        after.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    assert_source_capture_persisted(
        &orch,
        cid.as_str(),
        checked.check_receipts[0]
            .id
            .as_deref()
            .ok_or("missing native receipt ID")?,
    )?;
    let repeated = board
        .run_planned_check(cid.as_str(), "chk-source", Some(after.summary.revision))
        .await?;
    assert_eq!(
        repeated.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed
    );
    fs::OpenOptions::new()
        .write(true)
        .open(root.join("README.md"))?
        .set_len(768 * 1024 * 1024 + 1)?;
    let unavailable = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                expected_revision: repeated.summary.revision,
                ..request
            },
            "client",
        )
        .await
        .expect_err("unsupported capture must block acceptance");
    assert_eq!(
        unavailable.code,
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete
    );
    let final_detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(
        final_detail.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    Ok(())
}

/// Homebrew's Node.js loads a library beside it, so a copy of it cannot start on macOS.
#[cfg(unix)]
fn write_passing_program(program: &Path) -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    fs::write(program, "#!/bin/sh\nexit 0\n")?;
    fs::set_permissions(program, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(windows)]
fn write_passing_program(program: &Path) -> TestResult {
    let installed = std::env::split_paths(&std::env::var_os("PATH").ok_or("missing PATH")?)
        .map(|entry| entry.join("node.exe"))
        .find(|path| path.is_file())
        .ok_or("missing Node.js check fixture")?;
    fs::copy(installed, program)?;
    Ok(())
}

#[tokio::test]
async fn acceptance_stales_a_check_when_its_external_executable_changes() -> TestResult {
    let (_tmp, _orch, board, _repo) = setup_m2_board()?;
    let program_dir = tempfile::tempdir()?;
    let program = program_dir
        .path()
        .join(format!("check{}", std::env::consts::EXE_SUFFIX));
    write_passing_program(&program)?;
    let (cid, revision) =
        setup_source_capture_card(&board, program.to_str().ok_or("path")?).await?;
    let checked = board
        .run_planned_check(cid.as_str(), "chk-source", Some(revision))
        .await?;
    assert_eq!(
        checked.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed,
        "{:?}",
        checked.check_receipts[0]
    );
    fs::OpenOptions::new()
        .append(true)
        .open(program)?
        .write_all(b"toolchain drift")?;
    let _ = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                card_id: cid.clone(),
                expected_revision: checked.summary.revision,
                expected_product_snapshot_digest: checked.check_receipts[0]
                    .product_snapshot_digest
                    .clone(),
                note: None,
            },
            "client",
        )
        .await;
    let after = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: cid,
        project_id: None,
    })?;
    assert_eq!(
        after.check_receipts[0].status,
        WorkflowBoardCheckStatus::Stale
    );
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn only_an_unproven_check_start_locks_the_checkout() -> TestResult {
    let programs = tempfile::tempdir()?;
    let launcher = programs.path().join("tool.cmd");
    fs::write(&launcher, "@exit /b 0\r\n")?;
    let broken = programs.path().join("broken.exe");
    fs::write(&broken, "not a program")?;
    for (program, locks) in [(&launcher, false), (&broken, true)] {
        let (_tmp, _orch, board, _repo) = setup_m2_board()?;
        let (cid, revision) =
            setup_source_capture_card(&board, program.to_str().ok_or("path")?).await?;
        let first = board
            .run_planned_check(cid.as_str(), "chk-source", Some(revision))
            .await;
        let quarantined = |message: &str| message.contains("quarantined");
        assert_eq!(first.is_err_and(|error| quarantined(&error.message)), locks);
        let current = board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: cid.clone(),
            project_id: None,
        })?;
        let again = board
            .run_planned_check(cid.as_str(), "chk-source", Some(current.summary.revision))
            .await;
        assert_eq!(again.is_err(), locks);
    }
    Ok(())
}
