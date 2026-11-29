use super::{TestResult, compile, init_repo};
use legion_contracts::ids::{EnvironmentId, ThreadId};
use legion_orchestrator::{
    Orchestrator,
    outbox::{OutboxEffect, OutboxEffectExecutor, OutboxWorkerOptions},
};
use legion_persistence::{
    paths::{ServerDerivedPaths, ensure_server_directories},
    project_store::{CreateProjectInput, create_project},
    sqlite::SqliteStore,
};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::{
    ManagedSpecMcp, OrchestratorWorkflowAgentDriver, ProjectWorkflowBoardService,
    ProviderDriverMode, RuntimeOutboxExecutor, ScmWorkflowForgeDriver,
};
use legion_workflows::{
    WorkflowAgentDriver, WorkflowStore, builtin_stage_definitions,
    definitions::WorkflowDefinitionsManager,
    definitions_fs::WorkflowsLocation,
    traits::{
        AgentInterruptOutcome, AgentInterruptTarget, AgentResult, AgentStartInput, AgentTurn,
        WorkflowAgentError,
    },
};
use serde_json::json;
use std::{
    future::{Future, poll_fn},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Notify, oneshot};
type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
struct HeldDriver {
    inner: OrchestratorWorkflowAgentDriver,
    entered: Mutex<Option<oneshot::Sender<AgentTurn>>>,
    release: Arc<Notify>,
}
impl WorkflowAgentDriver for HeldDriver {
    fn start(&self, input: AgentStartInput) -> Boxed<'_, Result<AgentTurn, WorkflowAgentError>> {
        Box::pin(async move {
            let turn = self.inner.start(input).await?;
            if let Some(sender) = self.entered.lock().ok().and_then(|mut slot| slot.take()) {
                let _ = sender.send(turn.clone());
            }
            self.release.notified().await;
            Ok(turn)
        })
    }
    fn result(
        &self,
        turn: AgentTurn,
        quiet: Option<i64>,
    ) -> Boxed<'_, Result<AgentResult, WorkflowAgentError>> {
        self.inner.result(turn, quiet)
    }
    fn interrupt(
        &self,
        target: AgentInterruptTarget,
    ) -> Boxed<'_, Result<AgentInterruptOutcome, WorkflowAgentError>> {
        self.inner.interrupt(target)
    }
}
struct ObservedExecutor {
    inner: RuntimeOutboxExecutor,
    pending: Mutex<Option<oneshot::Sender<()>>>,
    finish: Arc<Notify>,
    first: AtomicBool,
}
impl OutboxEffectExecutor for ObservedExecutor {
    fn execute(&self, effect: OutboxEffect, will_retry: bool) -> Boxed<'_, Result<(), String>> {
        let first = self.first.swap(false, Ordering::SeqCst);
        let mut inner = self.inner.execute(effect, will_retry);
        Box::pin(async move {
            let result = poll_fn(|cx| {
                let result = inner.as_mut().poll(cx);
                if first
                    && result.is_pending()
                    && let Some(sender) = self.pending.lock().ok().and_then(|mut slot| slot.take())
                {
                    let _ = sender.send(());
                }
                result
            })
            .await;
            if first {
                self.finish.notified().await;
            }
            result
        })
    }
}
struct Fixture {
    temp: tempfile::TempDir,
    orch: Arc<Orchestrator>,
    board: Arc<ProjectWorkflowBoardService>,
    driver_entered: oneshot::Receiver<AgentTurn>,
    driver_release: Arc<Notify>,
}
fn setup() -> Result<Fixture, Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let paths = ServerDerivedPaths::derive(temp.path(), false, true);
    ensure_server_directories(&paths)?;
    let root = temp.path().join("repo");
    init_repo(&root)?;
    let store = SqliteStore::open(&paths.db_path)?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(root.to_string_lossy().as_ref()).with_project_id("project"),
    )?;
    let orch = Arc::new(Orchestrator::from_sqlite_store(store));
    let env = EnvironmentId::new("managed-spec-readiness")?;
    let (sender, driver_entered) = oneshot::channel();
    let driver_release = Arc::new(Notify::new());
    let driver = HeldDriver {
        inner: OrchestratorWorkflowAgentDriver::new(Arc::clone(&orch), paths.worktrees_dir.clone())
            .with_environment_id(env.clone()),
        entered: Mutex::new(Some(sender)),
        release: Arc::clone(&driver_release),
    };
    let manager = WorkflowDefinitionsManager::open_with_builtins(
        WorkflowStore::new(Arc::clone(orch.sink().db()))?,
        Arc::new(driver),
        Arc::new(ScmWorkflowForgeDriver::new(Arc::clone(orch.sink().db()))),
        WorkflowsLocation {
            directory: paths.state_dir.join("workflows"),
            single: None,
        },
        builtin_stage_definitions(),
        true,
    )?;
    let board = Arc::new(ProjectWorkflowBoardService::new(
        Arc::clone(&orch),
        paths.worktrees_dir,
        Some(paths.settings_path),
        env,
        Some(manager),
    ));
    Ok(Fixture {
        temp,
        orch,
        board,
        driver_entered,
        driver_release,
    })
}
#[tokio::test]
async fn real_stage_start_binds_before_outbound_managed_spec_dispatch() -> TestResult {
    let Fixture {
        temp,
        orch,
        board,
        driver_entered,
        driver_release,
    } = setup()?;
    let binary = compile(temp.path())?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"project","title":"Synthetic Spec","brief":"Inspect synthetic README only","sourceType":"idea","assistanceMode":"direct","modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required","workspaceStrategy":{"type":"root"}}))?)?;
    let card = created.summary.card_id.clone();
    let request = serde_json::from_value(
        json!({"cardId":card,"expectedRevision":created.summary.revision,"stage":"spec"}),
    )?;
    let start_board = Arc::clone(&board);
    let start = tokio::spawn(async move { start_board.start_stage(&request).await });
    let turn = driver_entered.await?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let broker = Arc::new(ManagedSpecMcp::for_listener(listener.local_addr()?).ok_or("loopback")?);
    let executor =
        RuntimeOutboxExecutor::new(Arc::clone(&orch)).with_managed_spec_mcp(Some(broker));
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: binary.to_string_lossy().into_owned(),
            args: vec!["app-server".into()],
            env: std::collections::BTreeMap::default(),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
    let (sender, pending) = oneshot::channel();
    let finish = Arc::new(Notify::new());
    let worker = orch.manual_outbox_worker(
        ObservedExecutor {
            inner: executor.clone(),
            pending: Mutex::new(Some(sender)),
            finish: Arc::clone(&finish),
            first: AtomicBool::new(true),
        },
        OutboxWorkerOptions {
            worker_id: "readiness".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let work = tokio::spawn(async move { worker.drain().await });
    pending.await?;
    assert_eq!(
        executor.non_acp_registry().active_count(),
        0,
        "child must not start before binding"
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
        let (linked,leases):(i64,i64)=conn.query_row("SELECT (SELECT COUNT(*) FROM workflow_board_stage_runs WHERE card_id=?1 AND thread_id IS NOT NULL),(SELECT COUNT(*) FROM auth_sessions WHERE method='managed-spec-mcp')",[card.as_str()],|row|Ok((row.get(0)?,row.get(1)?)))?;
        assert_eq!((linked, leases), (0, 0));
    }
    driver_release.notify_one();
    let started = start.await??;
    assert_eq!(started.thread_id.as_str(), turn.thread_id);
    finish.notify_one();
    work.await??;
    let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
    let payload:String=conn.query_row("SELECT group_concat(payload_json,char(10)) FROM orchestration_events WHERE aggregate_kind='thread' AND stream_id=?1",[started.thread_id.as_str()],|row|row.get(0))?;
    assert!(payload.contains("Managed proof: [redacted]"));
    assert!(!payload.contains("legion-managed-spec-v1."));
    drop(conn);
    assert!(
        orch.load_thread_state(&ThreadId::new(turn.thread_id)?)?
            .runs
            .iter()
            .all(|run| run.status == legion_contracts::orchestration::RunStatus::Completed)
    );
    Ok(())
}
