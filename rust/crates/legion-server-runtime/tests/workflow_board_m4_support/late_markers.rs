use super::{
    copy_ready_cli_fixture, execute_input,
    support::{TestResult, replay_model, setup_m2_board},
};
use legion_contracts::{
    ids::ProjectId,
    policy::RuntimeMode,
    workflow_board::{WorkflowBoardApplyCliImportInput, WorkflowBoardRequestErrorCode},
};
use std::{fs, path::Path};

#[tokio::test]
async fn post_import_active_cli_marker_blocks_root_execute_without_dispatch_or_marker_mutation()
-> TestResult {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let cli = copy_ready_cli_fixture(Path::new(&root))?;
    fs::write(
        Path::new(&root).join(".git/info/exclude"),
        ".legion-cli/index/\n.legion-cli/cache/\n",
    )?;
    let imported = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id: ProjectId::new("proj-board-1")?,
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: Some(true),
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: Some(RuntimeMode::FullAccess),
        interaction_mode: None,
        workspace_strategy: None,
    })?;
    let marker = cli.join("index/engine.lock");
    fs::create_dir_all(marker.parent().ok_or("marker parent")?)?;
    let payload = serde_json::to_vec(
        &serde_json::json!({"pid":std::process::id(),"runId":"post-import-cli-run"}),
    )?;
    fs::write(&marker, &payload)?;
    let error = board
        .start_stage(&execute_input(&imported.card_id, 1, Some(true)))
        .await
        .expect_err("a later compatible active CLI writer must block native Root dispatch");
    assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
    assert!(error.message.contains("engine.lock"), "{error}");
    assert_eq!(fs::read(&marker)?, payload);
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    for table in [
        "workflow_board_stage_runs",
        "orchestration_v2_projection_threads",
        "orchestration_v2_effect_outbox",
    ] {
        assert_eq!(
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row
                .get::<_, u64>(0))?,
            0,
            "{table}"
        );
    }
    Ok(())
}

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[tokio::test]
async fn unverifiable_compatible_marker_shapes_fail_closed_after_import() -> Result {
    for (relative, payload) in [
        ("index/engine.lock.steal", Vec::new()),
        (
            "cache/live-spawn.json",
            serde_json::to_vec(&serde_json::json!({"pid":std::process::id()}))?,
        ),
        (
            "cache/live-spawns/late.json",
            serde_json::to_vec(
                &serde_json::json!({"pid":std::process::id(),"childTerminationUncertain":true}),
            )?,
        ),
        ("cache/runs/late/resume.json", b"not-json".to_vec()),
        ("index/engine.lock", vec![b'x'; 64 * 1024 + 1]),
    ] {
        let (_temp, orchestrator, board, root) = setup_m2_board()?;
        let (cli, id) = import_ready(&board, Path::new(&root), None)?;
        let marker = write_marker(&cli, relative, &payload)?;
        let error = board
            .start_stage(&execute_input(&id, 1, Some(true)))
            .await
            .expect_err("known active or unverifiable marker must refuse dispatch");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::ContractConflict,
            "{relative}: {error}"
        );
        assert!(error.message.contains("Legion CLI"), "{error}");
        assert_eq!(fs::read(marker)?, payload);
        assert_dispatch_count(&orchestrator, 0)?;
    }
    Ok(())
}

#[tokio::test]
async fn known_stale_marker_is_preserved_and_does_not_claim_an_active_cli_writer() -> Result {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let (cli, id) = import_ready(&board, Path::new(&root), None)?;
    let pid = terminated_owned_pid()?;
    let payload = serde_json::to_vec(&serde_json::json!({"pid":pid}))?;
    let marker = write_marker(&cli, "index/engine.lock", &payload)?;
    board
        .start_stage(&execute_input(&id, 1, Some(true)))
        .await?;
    assert_eq!(
        fs::read(marker)?,
        payload,
        "read-only admission must not reclaim a known stale marker"
    );
    assert_dispatch_count(&orchestrator, 1)?;
    Ok(())
}

#[tokio::test]
async fn canonical_same_checkout_alias_is_blocked_but_prepared_isolated_worktree_remains_eligible()
-> Result {
    for isolated in [false, true] {
        let (temp, orchestrator, board, root) = setup_m2_board()?;
        let destination = if isolated {
            let destination = temp.path().join("prepared-isolated");
            let output = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["worktree", "add", "-b", "test/isolated-marker"])
                .arg(&destination)
                .output()?;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            destination
        } else {
            Path::new(&root).join(".")
        };
        let strategy = legion_contracts::orchestration::WorkspaceStrategy::ExistingWorktree {
            worktree_path: destination.to_string_lossy().into_owned(),
            branch: None,
        };
        let (cli, id) = import_ready(&board, Path::new(&root), Some(strategy))?;
        let payload = serde_json::to_vec(&serde_json::json!({"pid":std::process::id()}))?;
        let marker = write_marker(&cli, "index/engine.lock", &payload)?;
        let result = board.start_stage(&execute_input(&id, 1, Some(true))).await;
        if isolated {
            let started = result?;
            assert!(started.run_id.is_some());
            assert_dispatch_count(&orchestrator, 1)?;
        } else {
            assert_eq!(
                result.expect_err("a path alias is the same checkout").code,
                WorkflowBoardRequestErrorCode::ContractConflict
            );
            assert_dispatch_count(&orchestrator, 0)?;
        }
        assert_eq!(fs::read(marker)?, payload);
    }
    Ok(())
}

#[tokio::test]
async fn native_task_retry_rechecks_late_cli_marker_before_its_next_execute_attempt() -> Result {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let (cli, id) = import_ready(&board, Path::new(&root), None)?;
    let started = board
        .start_stage(&execute_input(&id, 1, Some(true)))
        .await?;
    let task = started.task_id.as_deref().ok_or("task")?;
    let failed = board
        .complete_task_from_stage(
            id.as_str(),
            started.stage_run_id.as_str(),
            task,
            "failed",
            Some("Controlled fixture failure before retry"),
        )
        .await?;
    let retry = board.retry_step(&serde_json::from_value(serde_json::json!({"cardId":id,"expectedRevision":failed.summary.revision,"stepKind":"task","targetId":task}))?).await?;
    let payload = serde_json::to_vec(&serde_json::json!({"pid":std::process::id()}))?;
    let marker = write_marker(&cli, "cache/live-spawn.json", &payload)?;
    let error = board
        .start_stage(&execute_input(&id, retry.revision, Some(true)))
        .await
        .expect_err("retry must repeat current source admission");
    assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
    assert!(error.message.contains("live-spawn.json"), "{error}");
    assert_dispatch_count(&orchestrator, 1)?;
    assert_eq!(fs::read(marker)?, payload);
    Ok(())
}

fn import_ready(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
    strategy: Option<legion_contracts::orchestration::WorkspaceStrategy>,
) -> Result<(std::path::PathBuf, legion_contracts::ids::WorkflowCardId)> {
    let cli = copy_ready_cli_fixture(root)?;
    fs::write(
        root.join(".git/info/exclude"),
        ".legion-cli/index/\n.legion-cli/cache/\n",
    )?;
    let applied = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id: ProjectId::new("proj-board-1")?,
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: Some(true),
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: Some(RuntimeMode::FullAccess),
        interaction_mode: None,
        workspace_strategy: strategy,
    })?;
    Ok((cli, applied.card_id))
}
fn write_marker(cli: &Path, relative: &str, payload: &[u8]) -> Result<std::path::PathBuf> {
    let path = cli.join(relative);
    fs::create_dir_all(path.parent().ok_or("marker directory")?)?;
    fs::write(&path, payload)?;
    Ok(path)
}
fn assert_dispatch_count(orchestrator: &legion_orchestrator::Orchestrator, count: u64) -> Result {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_stage_runs",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        count
    );
    Ok(())
}
fn terminated_owned_pid() -> Result<u32> {
    let mut child = std::process::Command::new("git")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let pid = child.id();
    assert!(child.wait()?.success());
    Ok(pid)
}

#[tokio::test]
async fn authorized_objective_rechecks_marker_and_preserves_its_unstarted_reservation_for_recovery()
-> Result {
    use legion_contracts::workflow_board::objective::ExecutionObjectiveStatus;
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let (cli, id) = import_ready(&board, Path::new(&root), None)?;
    let returned = board.return_for_revision(&serde_json::from_value(serde_json::json!({"cardId":id,"expectedRevision":1,"targetStage":"spec","reason":"Native review before authorized continuation"}))?).await?;
    Box::pin(super::reapprove_spec_and_plan_after_return(
        &board,
        &id,
        returned.revision,
        returned.card.spec.spec_digest.clone(),
    ))
    .await?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some("cli-objective-human".into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    board.authorize_execution_objective("cli-objective-human",&session,&serde_json::from_value(serde_json::json!({"objectiveId":"late-marker-objective","projectId":"proj-board-1","environmentId":"env-board-test","cardIds":[id],"maxDispatches":1}))?)?;
    let active = serde_json::to_vec(&serde_json::json!({"pid":std::process::id()}))?;
    let marker = write_marker(&cli, "index/engine.lock", &active)?;
    board.process_execution_objectives().await;
    let blocked = board.get_execution_objective("late-marker-objective")?;
    assert_eq!(blocked.status, ExecutionObjectiveStatus::Blocked);
    assert!(
        blocked
            .blocker
            .as_deref()
            .is_some_and(|message| message.contains("engine.lock")),
        "{:?}",
        blocked.blocker
    );
    assert_dispatch_count(&orchestrator, 0)?;
    assert_eq!(fs::read(&marker)?, active);
    let before: String = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.query_row("SELECT stable_launch_key FROM workflow_objective_dispatches WHERE objective_id='late-marker-objective'",[],|row|row.get(0))?
    };
    let stale = serde_json::to_vec(&serde_json::json!({"pid":terminated_owned_pid()?}))?;
    fs::write(&marker, &stale)?;
    board
        .set_execution_objective_status(
            "cli-objective-human",
            &session,
            "late-marker-objective",
            blocked.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    board.process_execution_objectives().await;
    assert_dispatch_count(&orchestrator, 1)?;
    assert_eq!(fs::read(&marker)?, stale);
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM workflow_objective_dispatches WHERE objective_id='late-marker-objective'",[],|row|row.get::<_,u64>(0))?,1);
    assert_eq!(conn.query_row("SELECT stable_launch_key FROM workflow_objective_dispatches WHERE objective_id='late-marker-objective'",[],|row|row.get::<_,String>(0))?,before);
    Ok(())
}

#[tokio::test]
async fn imported_planned_check_refuses_late_marker_before_any_runner_receipt() -> Result {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let (cli, id) = import_ready(&board, Path::new(&root), None)?;
    let card = board.get_card_detail(&serde_json::from_value(serde_json::json!({"cardId":id}))?)?;
    let check = card
        .checks
        .iter()
        .find(|check| check.argv.first().is_some_and(|exe| exe == "git"))
        .ok_or("inert local Git check")?;
    let before = check_receipt_count(&orchestrator)?;
    let payload = serde_json::to_vec(&serde_json::json!({"pid":std::process::id()}))?;
    let marker = write_marker(&cli, "index/engine.lock", &payload)?;
    let error = board
        .run_planned_check(id.as_str(), &check.id, None)
        .await
        .expect_err(
            "the shared manual/objective check preparation must refuse a source CLI writer",
        );
    assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
    assert!(error.message.contains("engine.lock"), "{error}");
    assert_eq!(check_receipt_count(&orchestrator)?, before);
    assert_eq!(fs::read(marker)?, payload);
    assert_dispatch_count(&orchestrator, 0)?;
    Ok(())
}

#[tokio::test]
async fn imported_source_drift_blocks_root_check_and_execute_without_native_mutation() -> Result {
    let (_temp, orchestrator, board, root) = setup_m2_board()?;
    let (cli, id) = import_ready(&board, Path::new(&root), None)?;
    let card = board.get_card_detail(&serde_json::from_value(serde_json::json!({"cardId":id}))?)?;
    let check = card
        .checks
        .iter()
        .find(|check| check.argv.first().is_some_and(|exe| exe == "git"))
        .ok_or("inert local Git check")?;
    let changed = cli.join("assumptions/ASM-0019.md");
    let bytes = b"---\nid: ASM-0019\n---\nChanged after native takeover\n";
    fs::write(&changed, bytes)?;
    let before = check_receipt_count(&orchestrator)?;
    let check_error = board
        .run_planned_check(id.as_str(), &check.id, None)
        .await
        .expect_err("the shared checkout must refuse checks against changed CLI source");
    let execute_error = board
        .start_stage(&execute_input(&id, 1, Some(true)))
        .await
        .expect_err("the shared checkout must refuse a launch against changed CLI source");
    for error in [check_error, execute_error] {
        assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
        assert!(
            error
                .message
                .contains("CLI source has changed since import"),
            "{error}"
        );
    }
    assert_eq!(check_receipt_count(&orchestrator)?, before);
    assert_dispatch_count(&orchestrator, 0)?;
    assert_eq!(fs::read(changed)?, bytes);
    Ok(())
}

fn check_receipt_count(orchestrator: &legion_orchestrator::Orchestrator) -> Result<u64> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_check_receipts",
        [],
        |row| row.get(0),
    )?)
}
