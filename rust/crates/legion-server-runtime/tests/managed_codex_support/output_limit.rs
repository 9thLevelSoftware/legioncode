use super::*;
#[tokio::test]
async fn oversized_non_acp_output_fails_exact_turn_and_retires_owned_process() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("repo");
    init_repo(&root)?;
    let binary = compile(temp.path())?;
    let store = SqliteStore::open_in_memory()?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(root.to_string_lossy().as_ref()).with_project_id("project"),
    )?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let orch = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&orch));
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: binary.to_string_lossy().into_owned(),
            args: vec!["app-server".into()],
            env: BTreeMap::new(),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
    let worker = orch.manual_outbox_worker(
        executor.clone(),
        OutboxWorkerOptions {
            worker_id: "bounded-output".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let mut command = create("bounded-output")?;
    let OrchestrationCommand::ThreadCreate(create) = &mut command else {
        return Err("create command".into());
    };
    create
        .initial_message
        .as_mut()
        .ok_or("initial message")?
        .text = "EXCEED_OUTPUT_LIMIT".into();
    orch.dispatch_command(&command, "2026-11-29T00:00:00Z")
        .await?;
    worker.drain().await?;
    let state = orch.load_thread_state(&ThreadId::new("bounded-output")?)?;
    assert_eq!(state.runs.len(), 1);
    assert_eq!(
        state.runs[0].status,
        legion_contracts::orchestration::RunStatus::Failed
    );
    assert_eq!(executor.non_acp_registry().active_count(), 0);
    let conn = db.lock().map_err(|_| "DB")?;
    let events:String=conn.query_row("SELECT group_concat(payload_json,char(10)) FROM orchestration_events WHERE aggregate_kind='thread' AND stream_id='bounded-output'",[],|row|row.get(0))?;
    assert!(events.contains("output limit"));
    assert!(
        events.len() < 65536,
        "oversized raw frame must not enter persisted protocol history"
    );
    eprintln!(
        "NON_ACP_OUTPUT_LIMIT runStatus=failed frameLimit=134217728 queueAllocationLimit=134217728 queueEvents=64 registryRetired=true rawFramePersisted=false"
    );
    Ok(())
}
