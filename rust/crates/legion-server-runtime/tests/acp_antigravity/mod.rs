//! Antigravity turns wait for the agent to confirm the model, but not forever.

use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use super::*;

struct Turn {
    _dir: TempDir,
    db: Arc<Mutex<rusqlite::Connection>>,
    orchestrator: Arc<Orchestrator>,
    executor: RuntimeOutboxExecutor,
    thread_id: ThreadId,
    run_id: RunId,
}

impl Turn {
    async fn queue(
        model: Option<&str>,
        timeout: Option<Duration>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let dir = TempDir::new()?;
        let repo_dir = dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir)?;
        init_minimal_git_repo(&repo_dir)?;
        let mut spec = AcpDriverSpec::new(compile_mock_acp(dir.path())?)
            .with_driver("antigravity")
            .with_session_model(model.map(str::to_owned));
        if let Some(timeout) = timeout {
            spec = spec.with_session_model_timeout(timeout);
        }
        let store = SqliteStore::open_in_memory()?;
        create_project(
            store.connection(),
            &CreateProjectInput::new(repo_dir.to_string_lossy().as_ref())
                .with_project_id("proj-model")
                .with_title("Model"),
        )?;
        let db = Arc::new(Mutex::new(store.into_connection()));
        let orchestrator = Arc::new(Orchestrator::new(Arc::clone(&db)));
        let executor = RuntimeOutboxExecutor::new(Arc::clone(&orchestrator));
        executor.register_driver("mock-acp", ProviderDriverMode::AcpCli(spec));
        let thread_id = ThreadId::new("thread-model")?;
        let command = make_thread_create(thread_id.as_str(), "proj-model", "ANSWER_ONLY")?;
        orchestrator
            .dispatch_command(&command, "2026-11-20T00:00:01.000Z")
            .await?;
        let run_id = orchestrator.load_thread_state(&thread_id)?.runs[0]
            .id
            .clone();
        Ok(Self {
            _dir: dir,
            db,
            orchestrator,
            executor,
            thread_id,
            run_id,
        })
    }

    async fn drain(&self) -> TestResult {
        self.orchestrator
            .manual_outbox_worker(
                self.executor.clone(),
                OutboxWorkerOptions {
                    worker_id: "model-test".to_owned(),
                    max_attempts: 1,
                    retry_delay_ms: 0,
                },
            )
            .drain()
            .await?;
        Ok(())
    }

    /// The run's status with every stored event as text.
    fn outcome(&self) -> Result<(RunStatus, String), Box<dyn std::error::Error>> {
        assert_eq!(self.executor.acp_registry().active_count(), 0);
        let status = self.orchestrator.load_thread_state(&self.thread_id)?.runs[0].status;
        let conn = self.db.lock().map_err(|_| "db mutex poisoned")?;
        let events = conn.query_row(
            "SELECT group_concat(payload_json, char(10)) FROM orchestration_events
             WHERE aggregate_kind = 'thread' AND stream_id = ?1",
            [self.thread_id.as_str()],
            |row| row.get(0),
        )?;
        Ok((status, events))
    }
}

async fn run_antigravity_turn(
    model: Option<&str>,
) -> Result<(RunStatus, String), Box<dyn std::error::Error>> {
    let turn = Turn::queue(model, None).await?;
    turn.drain().await?;
    turn.outcome()
}

/// Returns once the agent process is gone, because only its end closes the socket.
fn wait_for_exit(mut held: TcpStream) {
    let _ = held.read(&mut [0]);
}

#[tokio::test]
async fn antigravity_turn_runs_only_on_the_model_the_agent_confirms() -> TestResult {
    for model in [None, Some("gemini-4-carbon-low"), Some("slow-model")] {
        let (status, events) = run_antigravity_turn(model).await?;
        assert_eq!(status, RunStatus::Completed, "{model:?}: {events}");
    }
    for (model, message) in [
        ("gemini-4-carbon-high", "can't use the model"),
        ("unknown-model", "can't use the model"),
        ("signed-out", "agy login"),
    ] {
        let (status, events) = run_antigravity_turn(Some(model)).await?;
        assert_eq!(status, RunStatus::Failed, "{model}");
        assert!(events.contains(message), "{model}: {events}");
        assert!(!events.contains("process transport error"), "{model}");
    }
    Ok(())
}

#[tokio::test]
async fn an_agent_that_never_confirms_the_model_ends_the_turn() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let model = format!("silent-{}", listener.local_addr()?.port());
    let turn = Turn::queue(Some(&model), Some(Duration::from_secs(1))).await?;
    turn.drain().await?;
    let (status, events) = turn.outcome()?;
    assert_eq!(status, RunStatus::Failed);
    assert!(events.contains("didn't confirm the model"), "{events}");
    assert!(!events.contains("process transport error"), "{events}");
    wait_for_exit(listener.accept()?.0);
    Ok(())
}

#[tokio::test]
async fn stop_works_while_the_agent_has_not_confirmed_the_model() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let model = format!("silent-{}", listener.local_addr()?.port());
    let turn = Turn::queue(Some(&model), None).await?;
    let stop = async {
        let (held, _) = tokio::task::spawn_blocking(move || listener.accept()).await??;
        turn.orchestrator
            .dispatch_now(&OrchestrationCommand::RunInterrupt(RunInterruptCommand {
                command_id: CommandId::new("cmd-stop")?,
                thread_id: turn.thread_id.clone(),
                run_id: turn.run_id.clone(),
                reason: None,
                hold_queue: Some(false),
            }))
            .await?;
        Ok::<_, Box<dyn std::error::Error>>(held)
    };
    let (drained, held) = tokio::join!(turn.drain(), stop);
    drained?;
    let (status, events) = turn.outcome()?;
    assert_eq!(status, RunStatus::Interrupted, "{events}");
    wait_for_exit(held?);
    Ok(())
}
