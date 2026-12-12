//! Integration tests for live `Replay (dev)` turn execution, git checkpoint capture, and `BUG-02` rollback.

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{
    CheckpointId, CheckpointScopeId, CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId,
};
use legion_contracts::orchestration::{
    CheckpointRollbackCommand, CreationSource, InitialThreadMessage, ModelSelection,
    OrchestrationActor, OrchestrationCommand, ProviderInteractionMode, RunStatus,
    ThreadCreateCommand,
};
use legion_contracts::policy::RuntimeMode;
use legion_orchestrator::Orchestrator;
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::sqlite::SqliteStore;
use legion_scm::checkpoints::rollback::{RollbackCoordinator, RollbackIntent};
use legion_scm::checkpoints::store::CheckpointStore;
use legion_server_runtime::RuntimeOutboxExecutor;
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn run_git_ok(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = Command::new("git")
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git {args:?} failed: {stderr}").into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn init_git_repo_with_dirty_file(dir: &Path) -> TestResult {
    let _ = run_git_ok(dir, &["init"])?;
    let _ = run_git_ok(dir, &["config", "user.name", "Test User"])?;
    let _ = run_git_ok(dir, &["config", "user.email", "test@example.com"])?;
    let _ = run_git_ok(dir, &["config", "core.autocrlf", "false"])?;
    std::fs::write(dir.join("README.md"), "initial committed line\n")?;
    let _ = run_git_ok(dir, &["add", "README.md"])?;
    let _ = run_git_ok(dir, &["commit", "-m", "initial commit"])?;
    std::fs::write(dir.join("dirty.txt"), "pre-turn dirty content\n")?;
    Ok(())
}

fn build_replay_thread_cmd(
    project_id: ProjectId,
    thread_id: &ThreadId,
) -> Result<OrchestrationCommand, Box<dyn std::error::Error>> {
    Ok(OrchestrationCommand::ThreadCreate(ThreadCreateCommand {
        created_by: OrchestrationActor::User,
        creation_source: CreationSource::Web,
        command_id: CommandId::new(format!("create-{thread_id}"))?,
        thread_id: thread_id.clone(),
        project_id,
        title: "New thread".to_owned(),
        model_selection: ModelSelection {
            instance_id: ProviderInstanceId::new("replay-dev")?,
            model: "replay".to_owned(),
            options: None,
        },
        runtime_mode: RuntimeMode::Auto,
        interaction_mode: ProviderInteractionMode::Default,
        branch: None,
        worktree_path: None,
        link_origin: None,
        delegated_from: None,
        imported_native_thread: None,
        generate_title: None,
        initial_message: Some(InitialThreadMessage {
            message_id: MessageId::new(format!("msg-{thread_id}"))?,
            text: "Show showcase reply and capture workspace state".to_owned(),
            attachments: Vec::new(),
            context: None,
            title_seed: None,
            scheduled_task_id: None,
            sender_thread_id: None,
            workspace_strategy: None,
            output_schema: None,
        }),
        title_renamed: None,
        workflow_run: None,
    }))
}

fn verify_store_and_bug02_guard(
    db: &Arc<Mutex<rusqlite::Connection>>,
    thread_id: &ThreadId,
    cp_id: &CheckpointId,
    cp_ref: &str,
) -> TestResult {
    let conn = db
        .lock()
        .map_err(|_| "db mutex poisoned when checking CheckpointStore")?;
    let blob = CheckpointStore::new(&conn)
        .get_diff_blob(thread_id, 0, 1)?
        .ok_or("checkpoint diff blob missing from CheckpointStore")?;
    assert!(blob.diff.contains("pre-turn dirty content"));

    // BUG-02 guard: calling verify_pending_intent BEFORE ThreadRollback command MUST fail.
    let bogus_intent = RollbackIntent {
        thread_id: thread_id.clone(),
        command_id: CommandId::new("cmd-bogus-rollback")?,
        checkpoint_id: cp_id.clone(),
        scope_id: Some(CheckpointScopeId::new("root")?),
        checkpoint_ref: cp_ref.parse()?,
        restore_files: true,
        worktree_is_shared: false,
    };
    assert!(RollbackCoordinator::verify_pending_intent(&conn, &bogus_intent).is_err());
    Ok(())
}

#[tokio::test]
async fn replay_turn_captures_git_checkpoint_and_bug02_rollback_restores_workspace() -> TestResult {
    let repo_dir = TempDir::new()?;
    let (store, project_id) = setup_project(repo_dir.path())?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let orchestrator = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&orchestrator));
    let worker = orchestrator.manual_outbox_worker(
        executor,
        OutboxWorkerOptions {
            worker_id: "test-replay-worker".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );

    let thread_id = ThreadId::new("thread-replay-1")?;
    let create_cmd = build_replay_thread_cmd(project_id.clone(), &thread_id)?;
    let _ = orchestrator
        .dispatch_command(&create_cmd, "2026-11-20T00:00:01.000Z")
        .await?;
    let drain_stats = worker.drain().await?;
    assert!(drain_stats.completed >= 2);

    let state = orchestrator.load_thread_state(&thread_id)?;
    let thread = state.thread.ok_or("thread should exist after turn")?;
    assert_eq!(
        thread.title,
        "Show showcase reply and capture workspace state"
    );
    assert_eq!(state.runs.len(), 1);
    assert_eq!(state.runs[0].status, RunStatus::Completed);
    let cp_id = state.runs[0]
        .checkpoint_id
        .clone()
        .ok_or("checkpoint_id must be attached after outbox drain")?;
    assert!(state.known_checkpoints.contains(&cp_id));

    let owned_ref = {
        let conn = db.lock().map_err(|_| "db mutex poisoned")?;
        legion_server_runtime::GitCheckpointEngine::new()
            .find_checkpoint_ref(&conn, thread_id.as_str(), cp_id.as_str())?
            .ok_or("checkpoint ref missing")?
    };
    let cp_ref = owned_ref.as_str();
    let scope = cp_ref.split('/').nth(4).ok_or("missing scope")?;
    assert_ne!(scope, "root");
    let commit_sha = run_git_ok(repo_dir.path(), &["rev-parse", "--verify", cp_ref])?;
    assert_ne!(commit_sha, "");
    verify_store_and_bug02_guard(&db, &thread_id, &cp_id, cp_ref)?;
    std::fs::write(repo_dir.path().join("dirty.txt"), "second snapshot")?;
    let other = ThreadId::new("thread-replay-2")?;
    let second = build_replay_thread_cmd(project_id, &other)?;
    orchestrator
        .dispatch_command(&second, "2026-11-20T00:00:01.500Z")
        .await?;
    worker.drain().await?;
    let other_state = orchestrator.load_thread_state(&other)?;
    assert_ne!(
        other_state.runs[0]
            .checkpoint_id
            .as_ref()
            .ok_or("missing second checkpoint")?,
        &cp_id
    );
    assert_eq!(
        commit_sha,
        run_git_ok(repo_dir.path(), &["rev-parse", "--verify", cp_ref])?
    );
    // An alias can move after capture. Restore must still resolve the immutable object.
    run_git_ok(repo_dir.path(), &["update-ref", cp_ref, "HEAD"])?;

    corrupt_workspace(repo_dir.path())?;

    let invalid = OrchestrationCommand::CheckpointRollback(CheckpointRollbackCommand {
        restore_files: Some(true),
        command_id: CommandId::new("wrong-scope")?,
        thread_id: thread_id.clone(),
        scope_id: CheckpointScopeId::new("root")?,
        checkpoint_id: cp_id.clone(),
    });
    orchestrator
        .dispatch_command(&invalid, "2026-11-20T00:00:01.750Z")
        .await?;
    worker.drain().await?;
    assert_recovery(&orchestrator, &thread_id)?;
    assert!(repo_dir.path().join("extra-untracked.txt").exists());
    let rollback_cmd = OrchestrationCommand::CheckpointRollback(CheckpointRollbackCommand {
        restore_files: Some(true),
        command_id: CommandId::new("cmd-rollback-1")?,
        thread_id: thread_id.clone(),
        scope_id: CheckpointScopeId::new(scope)?,
        checkpoint_id: cp_id,
    });
    let _ = orchestrator
        .dispatch_command(&rollback_cmd, "2026-11-20T00:00:02.000Z")
        .await?;
    let _ = worker.drain().await?;

    assert_restored(repo_dir.path())?;
    let after_state = orchestrator.load_thread_state(&thread_id)?;
    let after_thread = after_state.thread.ok_or("thread missing after rollback")?;
    assert!(after_thread.rollback_request_id.is_none());
    assert!(CheckpointId::new("   ").is_err());
    Ok(())
}

fn corrupt_workspace(repo: &Path) -> TestResult {
    std::fs::write(repo.join("README.md"), "corrupted by later step\n")?;
    std::fs::write(repo.join("dirty.txt"), "overwritten dirty content\n")?;
    std::fs::write(repo.join("extra-untracked.txt"), "should be cleaned\n")?;

    Ok(())
}

fn setup_project(repo: &Path) -> Result<(SqliteStore, ProjectId), Box<dyn std::error::Error>> {
    init_git_repo_with_dirty_file(repo)?;

    let store = SqliteStore::open_in_memory()?;
    let project_id = ProjectId::new("proj-replay-1")?;
    let ws_str = repo.to_string_lossy().into_owned();
    let _ = create_project(
        store.connection(),
        &CreateProjectInput::new(&ws_str)
            .with_project_id(project_id.as_str())
            .with_title("Replay Test Repo")
            .with_now_iso("2026-11-20T00:00:00.000Z"),
    )?;

    Ok((store, project_id))
}

fn assert_recovery(orchestrator: &Orchestrator, thread_id: &ThreadId) -> TestResult {
    let failed = orchestrator
        .load_thread_state(thread_id)?
        .thread
        .ok_or("missing thread")?;
    assert!(failed.rollback_request_id.is_none());
    let failure = failed
        .rollback_failure
        .flatten()
        .ok_or("recovery explanation missing")?;
    assert_eq!(failure["requestId"], "wrong-scope");
    assert!(
        failure["message"]
            .as_str()
            .is_some_and(|s| s.contains("scope"))
    );
    Ok(())
}

fn assert_restored(dir: &Path) -> TestResult {
    assert_eq!(
        std::fs::read_to_string(dir.join("README.md"))?,
        "initial committed line\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("dirty.txt"))?,
        "pre-turn dirty content\n"
    );
    assert!(!dir.join("extra-untracked.txt").exists());

    Ok(())
}
