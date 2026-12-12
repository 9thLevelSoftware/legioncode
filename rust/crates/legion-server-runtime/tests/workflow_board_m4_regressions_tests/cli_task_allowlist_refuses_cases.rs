use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "One source fixture verifies lossless contract admission and pre-write refusal across current, stale and omitted digests"
)]
fn cli_task_allowlist_refuses_lossy_scope_without_writes() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let cli = copy_fixture_cli(Path::new(&repo))?;
    let path = cli.join("tasks/TSK-0001.md");
    let raw_fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.legion-cli");
    copy_dir_recursive(&raw_fixture, &cli)?;
    let raw_input = serde_json::from_value(serde_json::json!({"projectId":"proj-board-1"}))?;
    let raw_preview = board.preview_cli_import(&raw_input)?;
    assert!(!raw_preview.can_apply);
    assert!(
        raw_preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("filesForbidden"))
    );
    cli_fixture_support::prepare_native_supported_cli_task_fixture(&cli)?;
    let original = fs::read_to_string(&path)?;
    let allowed = "  filesAllowed:\n    - apps/mobile/vite.config.ts\n";
    assert!(original.contains(allowed));
    let input = serde_json::from_value(serde_json::json!({"projectId":"proj-board-1"}))?;
    let valid = board.preview_cli_import(&input)?;
    assert!(valid.can_apply);
    let before = orch
        .sink()
        .db()
        .lock()
        .map_err(|_| "db lock")?
        .total_changes();
    let allowlist_cases = [
        "",
        "  filesAllowed: null\n",
        "  filesAllowed: []\n",
        "  filesAllowed: README.md\n",
        "  filesAllowed: [42]\n",
        "  filesAllowed: ['']\n",
        "  filesAllowed: [apps/mobile/vite.config.ts, ../outside]\n",
        "  filesAllowed: ['src/**']\n",
        "  filesAllowed: ['GIT~1/config']\n",
    ];
    let forbidden = &original[original.find("  filesForbidden:").ok_or("forbidden")?
        ..original.find("  expectedArtifacts:").ok_or("artifacts")?];
    let commands = &original[original.find("  verificationCommands:").ok_or("commands")?
        ..original.find("  maxFilesTouched:").ok_or("max files")?];
    let cases = allowlist_cases
        .into_iter()
        .map(|replacement| (allowed, replacement, "filesAllowed"))
        .chain([
            (forbidden, "  filesForbidden: null\n", "filesForbidden"),
            (
                forbidden,
                "  filesForbidden: ['.git/**']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/../private']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/file?.ts']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/**/private']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: [apps/mobile/vite.config.ts]\n",
                "filesForbidden",
            ),
            (
                commands,
                "  verificationCommands: null\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node first && node second']\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node first', 42]\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node \"unterminated']\n",
                "verificationCommands",
            ),
        ]);
    for (field, replacement, diagnostic) in cases {
        fs::write(&path, original.replace(field, replacement))?;
        let preview = board.preview_cli_import(&input)?;
        assert!(!preview.can_apply, "{replacement}");
        assert!(preview.refusal_reason.as_deref().is_some_and(|reason| {
            reason.contains(&format!("tasks/TSK-0001.md: contract.{diagnostic}"))
        }));
        assert_eq!(preview.historical_receipts, valid.historical_receipts);
        for digest in [
            None,
            Some(valid.source_digest.clone()),
            Some(preview.source_digest),
        ] {
            let mut request = serde_json::json!({"projectId":"proj-board-1"});
            if let Some(digest) = digest {
                request["expectedSourceDigest"] = digest.into();
            }
            let request = serde_json::from_value(request)?;
            let error = board
                .apply_cli_import(&request)
                .expect_err("invalid scope must not import");
            assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
        }
        assert_eq!(
            fs::read_to_string(&path)?,
            original.replace(field, replacement)
        );
        assert_eq!(
            orch.sink()
                .db()
                .lock()
                .map_err(|_| "db lock")?
                .total_changes(),
            before
        );
    }
    let nested = Path::new(&repo).join("imports/nested-cli");
    copy_dir_recursive(&cli, &nested)?;
    let nested_input = serde_json::from_value(
        serde_json::json!({"projectId":"proj-board-1", "cliDir":"imports/nested-cli"}),
    )?;
    let nested_preview = board.preview_cli_import(&nested_input)?;
    assert!(!nested_preview.can_apply);
    assert!(
        nested_preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason
                .contains("imports/nested-cli/tasks/TSK-0001.md: contract.verificationCommands"))
    );
    let quoted = r#"node "test/check file.js" C:\work\check.js"#;
    fs::write(
        &path,
        original.replace(
            commands,
            &format!(
                "  verificationCommands: {}\n",
                serde_json::to_string(&[quoted])?
            ),
        ),
    )?;
    let second_path = cli.join("tasks/TSK-0002.md");
    let second = fs::read_to_string(&second_path)?;
    let forbidden_field = &second[second.find("  filesForbidden:").ok_or("second forbidden")?
        ..second
            .find("  expectedArtifacts:")
            .ok_or("second artifacts")?];
    let command_field = &second[second
        .find("  verificationCommands:")
        .ok_or("second commands")?
        ..second.find("  maxFilesTouched:").ok_or("second max")?];
    fs::write(
        second_path,
        second
            .replace(forbidden_field, "")
            .replace(command_field, ""),
    )?;
    let current = board.preview_cli_import(&input)?;
    assert!(current.can_apply);
    let request = serde_json::from_value(
        serde_json::json!({"projectId":"proj-board-1", "expectedSourceDigest":current.source_digest}),
    )?;
    let imported = board.apply_cli_import(&request)?;
    let task = imported
        .tasks
        .iter()
        .find(|task| task.task_id == "TSK-0001")
        .ok_or("imported task")?;
    assert_eq!(task.files_allowed, vec!["apps/mobile/vite.config.ts"]);
    assert_eq!(
        task.files_forbidden,
        Some(vec![
            ".legion-cli/config.yaml".into(),
            ".legion-cli/index/**".into(),
            ".env".into(),
            ".env.*".into(),
            ".repos/**".into(),
            ".t3/**".into()
        ])
    );
    assert_eq!(
        task.verification_commands,
        Some(vec![vec![
            "node".into(),
            "test/check file.js".into(),
            r"C:\work\check.js".into()
        ]])
    );
    let second = imported
        .tasks
        .iter()
        .find(|task| task.task_id == "TSK-0002")
        .ok_or("second task")?;
    assert_eq!(second.files_forbidden, None);
    assert_eq!(second.verification_commands, None);
    Ok(())
}
