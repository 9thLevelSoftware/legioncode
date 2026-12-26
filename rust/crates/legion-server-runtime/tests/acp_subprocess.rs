//! Integration tests for live external ACP stdio subprocess turns & `JobProcessSupervisor` interrupts (`BUG-09`, `BUG-12`).

mod turn_clock;

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, RunId, ThreadId};
use legion_contracts::orchestration::{
    CreationSource, DomainEventPayload, InitialThreadMessage, ModelSelection, OrchestrationActor,
    OrchestrationCommand, ProviderInteractionMode, RunInterruptCommand, RunStatus,
    ThreadCreateCommand,
};
use legion_contracts::policy::RuntimeMode;
use legion_orchestrator::Orchestrator;
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::sqlite::SqliteStore;
use legion_server_runtime::{
    AcpDriverSpec, ManagedSpecMcp, ProviderDriverMode, RuntimeOutboxExecutor,
};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const MOCK_ACP_BIN_SRC: &str = r##"
use std::io::{self, BufRead, Write};

fn emit(line: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn json_id(line: &str) -> String {
    if let Some(pos) = line.find("\"id\":") {
        let rest = line[pos + 5..].trim_start();
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        if end > 0 {
            return rest[..end].to_owned();
        }
    }
    "1".to_owned()
}

fn main() {
    let mut hang_mode = false;
    let mut managed_header = None;
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines().map_while(Result::ok);
    while let Some(line) = lines.next() {
        let id = json_id(&line);
        if line.contains("\"method\":\"initialize\"") {
            emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"protocolVersion":1,"agentCapabilities":{{"mcpCapabilities":{{"http":true}}}}}}}}"#));
        } else if line.contains("\"method\":\"session/new\"") {
            managed_header = line.split_once("Bearer legion-managed-spec-v1.")
                .and_then(|(_, value)| value.split('"').next())
                .map(|value| format!("legion-managed-spec-v1.{value}"));
            emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"sessionId":"acp-sess-1"}}}}"#));
        } else if line.contains("\"method\":\"session/set_config_option\"") {
            if line.contains("unknown-model") {
                emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32602,"message":"Unknown model ID"}}}}"#));
            } else if line.contains("signed-out") {
                emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32000,"message":"Authentication required"}}}}"#));
            } else {
                emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"configOptions":[{{"id":"model","currentValue":"gemini-4-carbon"}},{{"id":"thought_level","currentValue":"low"}}]}}}}"#));
            }
        } else if line.contains("\"method\":\"session/prompt\"") {
            if line.contains("ANSWER_ONLY") {
                emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"stopReason":"end_turn"}}}}"#));
                break;
            }
            if line.contains("REFLECT_MANAGED_TEST_HEADER") {
                let reflected = managed_header.as_deref().unwrap_or("missing");
                emit(&format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"acp-sess-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Managed proof: {reflected}"}}}}}}}}"#));
                eprintln!("Managed diagnostic: {reflected}");
                emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-1,"message":"Managed explicit error: {reflected}"}}}}"#));
                break;
            }
            if line.contains("HANG_UNTIL_KILLED") {
                hang_mode = true;
                emit(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Working before interrupt..."}}}}"#);
                // Block waiting for `session/cancel` or process kill.
                for next in lines.by_ref() {
                    if next.contains("session/cancel") {
                        emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"stopReason":"cancelled"}}}}"#));
                        break;
                    }
                }
                break;
            }
            emit(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-1","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Planning step "}}}}"#);
            emit(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-1","update":{"sessionUpdate":"tool_call","toolCallId":"tc-1","title":"Check workspace","kind":"execute","status":"in_progress","rawInput":{"cmd":"echo hi"}}}}"#);
            emit(r#"{"jsonrpc":"2.0","id":9001,"method":"session/request_permission","params":{"sessionId":"acp-sess-1","toolCall":{"toolCallId":"tc-1","title":"Check workspace","kind":"execute","status":"pending"},"options":[{"optionId":"opt-allow","name":"Allow once","kind":"allow_once"}]}}"#);
            let perm_reply = lines.next().unwrap_or_default();
            let approved = perm_reply.contains("\"opt-allow\"");
            emit(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-sess-1","update":{"sessionUpdate":"tool_call_update","toolCallId":"tc-1","kind":"execute","status":"completed","rawOutput":{"ok":true}}}}"#);
            let reply_text = if approved { "ACP permission approved and completed." } else { "Permission missing." };
            emit(&format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"acp-sess-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{reply_text}"}}}}}}}}"#));
            emit(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"stopReason":"end_turn"}}}}"#));
        }
    }
    let _ = hang_mode;
}
"##;

fn compile_mock_acp(dir: &Path) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let src_path = dir.join("mock_acp.rs");
    let bin_name = format!("mock_acp{}", std::env::consts::EXE_SUFFIX);
    let bin_path = dir.join(bin_name);
    std::fs::write(&src_path, MOCK_ACP_BIN_SRC)?;
    let out = Command::new("rustc")
        .arg(&src_path)
        .arg("-o")
        .arg(&bin_path)
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("rustc mock_acp failed: {stderr}").into());
    }
    Ok(bin_path)
}

#[tokio::test]
async fn acp_managed_spec_transport_redacts_echoed_headers() -> TestResult {
    let dir = TempDir::new()?;
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir)?;
    init_minimal_git_repo(&repo_dir)?;
    let bin_path = compile_mock_acp(dir.path())?;
    let store = SqliteStore::open_in_memory()?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(repo_dir.to_string_lossy().as_ref())
            .with_project_id("proj-acp-managed")
            .with_title("ACP managed"),
    )?;
    store.connection().execute_batch(
        "INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at)
         VALUES('card','proj-acp-managed','Card','spec','active','now','now');
         INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,
             provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at)
         VALUES('run','card','spec',1,'launch','running',1,'mock-acp','model','full-access',
             'default','{}','thread-acp-managed','now','now');",
    )?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let orchestrator = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let broker =
        Arc::new(ManagedSpecMcp::for_listener(listener.local_addr()?).ok_or("loopback endpoint")?);
    let executor =
        RuntimeOutboxExecutor::new(Arc::clone(&orchestrator)).with_managed_spec_mcp(Some(broker));
    executor.register_driver(
        "mock-acp",
        ProviderDriverMode::AcpCli(AcpDriverSpec::new(&bin_path)),
    );
    let worker = orchestrator.manual_outbox_worker(
        executor,
        OutboxWorkerOptions {
            worker_id: "managed-acp-test".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let thread_id = ThreadId::new("thread-acp-managed")?;
    let cmd = make_thread_create(
        thread_id.as_str(),
        "proj-acp-managed",
        "REFLECT_MANAGED_TEST_HEADER",
    )?;
    orchestrator
        .dispatch_command(&cmd, "2026-11-20T00:00:01.000Z")
        .await?;
    worker.drain().await?;
    let conn = db.lock().map_err(|_| "db mutex poisoned")?;
    let payload: String = conn.query_row(
        "SELECT group_concat(payload_json, char(10)) FROM orchestration_events
         WHERE aggregate_kind = 'thread' AND stream_id = ?1",
        [thread_id.as_str()],
        |row| row.get(0),
    )?;
    assert!(payload.contains("Managed proof: [redacted]"));
    assert!(payload.contains("Managed explicit error: [redacted]"));
    assert!(!payload.contains("legion-managed-spec-v1."));
    Ok(())
}

fn init_minimal_git_repo(dir: &Path) -> TestResult {
    for args in [
        vec!["init"],
        vec!["config", "user.name", "Test User"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "core.autocrlf", "false"],
    ] {
        let out = Command::new("git")
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(args)
            .output()?;
        if !out.status.success() {
            return Err("git setup failed".into());
        }
    }
    std::fs::write(dir.join("main.txt"), "hello acp\n")?;
    let _ = Command::new("git")
        .current_dir(dir)
        .args(["add", "main.txt"])
        .output()?;
    let _ = Command::new("git")
        .current_dir(dir)
        .args(["commit", "-m", "init"])
        .output()?;
    Ok(())
}

fn make_thread_create(
    thread_id: &str,
    project_id: &str,
    prompt: &str,
) -> Result<OrchestrationCommand, Box<dyn std::error::Error>> {
    Ok(OrchestrationCommand::ThreadCreate(ThreadCreateCommand {
        created_by: OrchestrationActor::User,
        creation_source: CreationSource::Web,
        command_id: CommandId::new(format!("cmd-create-{thread_id}"))?,
        thread_id: ThreadId::new(thread_id)?,
        project_id: ProjectId::new(project_id)?,
        title: "New thread".to_owned(),
        model_selection: ModelSelection {
            instance_id: ProviderInstanceId::new("mock-acp")?,
            model: "mock-model".to_owned(),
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
            message_id: MessageId::new(format!("msg-user-{thread_id}"))?,
            text: prompt.to_owned(),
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

#[tokio::test]
async fn acp_live_subprocess_streams_handles_permissions_and_captures_checkpoint() -> TestResult {
    let dir = TempDir::new()?;
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir)?;
    init_minimal_git_repo(&repo_dir)?;
    let bin_path = compile_mock_acp(dir.path())?;

    let store = SqliteStore::open_in_memory()?;
    let _ = create_project(
        store.connection(),
        &CreateProjectInput::new(repo_dir.to_string_lossy().as_ref())
            .with_project_id("proj-acp-1")
            .with_title("ACP Repo")
            .with_now_iso("2026-11-20T00:00:00.000Z"),
    )?;

    let db = Arc::new(Mutex::new(store.into_connection()));
    let orchestrator = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&orchestrator));
    executor.register_driver(
        "mock-acp",
        ProviderDriverMode::AcpCli(AcpDriverSpec::new(&bin_path)),
    );
    let worker = orchestrator.manual_outbox_worker(
        executor.clone(),
        OutboxWorkerOptions {
            worker_id: "test-acp-worker".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );

    let thread_id = ThreadId::new("thread-acp-1")?;
    let mut cmd = make_thread_create("thread-acp-1", "proj-acp-1", "Run ACP check")?;
    if let OrchestrationCommand::ThreadCreate(create) = &mut cmd {
        create.runtime_mode = RuntimeMode::ApprovalRequired;
    }
    let _ = orchestrator
        .dispatch_command(&cmd, "2026-11-20T00:00:01.000Z")
        .await?;

    let mut requests = orchestrator.subscribe();
    let response = async {
        while let Some(event) = requests.recv().await {
            if let DomainEventPayload::RuntimeRequestUpdated(request) = event.event.payload
                && request.status == "pending"
            {
                orchestrator
                    .dispatch_now(&OrchestrationCommand::RuntimeRequestRespond(
                        legion_contracts::orchestration::RuntimeRequestRespondCommand {
                            command_id: CommandId::new("approve-acp")?,
                            thread_id: thread_id.clone(),
                            request_id: request.id,
                            decision: Some(
                                legion_contracts::orchestration::ProviderApprovalDecision::Accept,
                            ),
                            feedback: None,
                            answers: None,
                            attachments_by_question_id: None,
                        },
                    ))
                    .await?;
                return Ok::<(), Box<dyn std::error::Error>>(());
            }
        }
        Err("missing ACP request".into())
    };
    let (drain_stats, approval) = tokio::join!(worker.drain(), response);
    approval?;
    let drain_stats = drain_stats?;
    assert!(drain_stats.completed >= 2);
    assert_eq!(executor.acp_registry().active_count(), 0);

    let state = orchestrator.load_thread_state(&thread_id)?;
    assert_eq!(state.runs.len(), 1);
    assert_eq!(state.runs[0].status, RunStatus::Completed);
    assert!(state.runs[0].checkpoint_id.is_some());
    turn_clock::assert_turn_times(&orchestrator, &thread_id)?;

    let conn = db.lock().map_err(|_| "db mutex poisoned")?;
    let events = legion_orchestrator::sink::event_codec::load_thread_events(&conn, &thread_id, 0)?;
    let saw_assistant = events.iter().any(|row| {
        matches!(
            &row.event.payload,
            DomainEventPayload::MessageUpdated(msg)
                if msg.role == "assistant"
                    && !msg.streaming
                    && msg.text == "ACP permission approved and completed."
        )
    });
    assert!(saw_assistant);
    Ok(())
}

#[tokio::test]
async fn acp_interrupt_terminates_live_child_tree_cleanly() -> TestResult {
    let dir = TempDir::new()?;
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir)?;
    init_minimal_git_repo(&repo_dir)?;
    let bin_path = compile_mock_acp(dir.path())?;

    let store = SqliteStore::open_in_memory()?;
    let _ = create_project(
        store.connection(),
        &CreateProjectInput::new(repo_dir.to_string_lossy().as_ref())
            .with_project_id("proj-acp-int")
            .with_title("ACP Interrupt Repo")
            .with_now_iso("2026-11-20T00:00:00.000Z"),
    )?;

    let db = Arc::new(Mutex::new(store.into_connection()));
    let orchestrator = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&orchestrator));
    executor.register_driver(
        "mock-acp",
        ProviderDriverMode::AcpCli(AcpDriverSpec::new(&bin_path)),
    );

    let mut events_sub = orchestrator.subscribe();
    let thread_id = ThreadId::new("thread-acp-int")?;
    let cmd = make_thread_create("thread-acp-int", "proj-acp-int", "HANG_UNTIL_KILLED")?;
    let dispatch = orchestrator
        .dispatch_command(&cmd, "2026-11-20T00:00:01.000Z")
        .await?;
    let run_id = RunId::new(
        dispatch
            .outcome
            .events
            .iter()
            .find_map(|e| e.event.run_id.as_ref().map(|r| r.as_str().to_owned()))
            .ok_or("expected run_id from ThreadCreate")?,
    )?;

    let worker = orchestrator.manual_outbox_worker(
        executor.clone(),
        OutboxWorkerOptions {
            worker_id: "test-acp-turn".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let mut turn_handle = tokio::spawn(async move { worker.run_once().await });

    // Wait reactively on `EventPubSub` until child emits first streaming assistant chunk.
    loop {
        tokio::select! {
            ev = events_sub.recv() => {
                let ev = ev.ok_or("event pubsub closed")?;
                if matches!(
                    ev.event.payload,
                    DomainEventPayload::MessageUpdated(ref msg) if msg.role == "assistant"
                ) {
                    break;
                }
            }
            done = &mut turn_handle => {
                return Err(format!("turn_handle exited early before emitting assistant chunk: {done:?}").into());
            }
        }
    }
    assert_eq!(executor.acp_registry().active_count(), 1);

    let interrupt_cmd = OrchestrationCommand::RunInterrupt(RunInterruptCommand {
        command_id: CommandId::new("cmd-int-1")?,
        thread_id: thread_id.clone(),
        run_id,
        reason: Some("user cancelled".to_owned()),
        hold_queue: Some(false),
    });
    let _ = orchestrator
        .dispatch_command(&interrupt_cmd, "2026-11-20T00:00:02.000Z")
        .await?;

    let turn_res = turn_handle.await??;
    assert!(turn_res);
    assert_eq!(executor.acp_registry().active_count(), 0);

    let int_worker = orchestrator.manual_outbox_worker(
        executor.clone(),
        OutboxWorkerOptions {
            worker_id: "test-acp-interrupt".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let int_stats = int_worker.drain().await?;
    assert!(int_stats.completed >= 1);
    assert_eq!(executor.acp_registry().active_count(), 0);

    let final_state = orchestrator.load_thread_state(&thread_id)?;
    assert_eq!(final_state.runs[0].status, RunStatus::Interrupted);
    Ok(())
}

/// Runs one Antigravity turn and returns its status with every stored event as text.
async fn run_antigravity_turn(
    model: Option<&str>,
) -> Result<(RunStatus, String), Box<dyn std::error::Error>> {
    let dir = TempDir::new()?;
    let repo_dir = dir.path().join("repo");
    std::fs::create_dir_all(&repo_dir)?;
    init_minimal_git_repo(&repo_dir)?;
    let bin_path = compile_mock_acp(dir.path())?;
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
    executor.register_driver(
        "mock-acp",
        ProviderDriverMode::AcpCli(
            AcpDriverSpec::new(&bin_path)
                .with_driver("antigravity")
                .with_session_model(model.map(str::to_owned)),
        ),
    );
    let worker = orchestrator.manual_outbox_worker(
        executor,
        OutboxWorkerOptions {
            worker_id: "model-test".to_owned(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let thread_id = ThreadId::new("thread-model")?;
    let command = make_thread_create(thread_id.as_str(), "proj-model", "ANSWER_ONLY")?;
    orchestrator
        .dispatch_command(&command, "2026-11-20T00:00:01.000Z")
        .await?;
    worker.drain().await?;
    let status = orchestrator.load_thread_state(&thread_id)?.runs[0].status;
    let conn = db.lock().map_err(|_| "db mutex poisoned")?;
    let events = conn.query_row(
        "SELECT group_concat(payload_json, char(10)) FROM orchestration_events
         WHERE aggregate_kind = 'thread' AND stream_id = ?1",
        [thread_id.as_str()],
        |row| row.get(0),
    )?;
    Ok((status, events))
}

#[tokio::test]
async fn antigravity_turn_runs_only_on_the_model_the_agent_confirms() -> TestResult {
    for model in [None, Some("gemini-4-carbon-low")] {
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
