#![forbid(unsafe_code)]
use legion_contracts::{
    ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId},
    orchestration::{
        CreationSource, InitialThreadMessage, ModelSelection, OrchestrationActor,
        OrchestrationCommand, ProviderInteractionMode, ThreadCreateCommand,
    },
    policy::RuntimeMode,
};
use legion_orchestrator::{Orchestrator, outbox::OutboxWorkerOptions};
use legion_persistence::{
    project_store::{CreateProjectInput, create_project},
    sqlite::SqliteStore,
};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::{ManagedSpecMcp, ProviderDriverMode, RuntimeOutboxExecutor};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
#[path = "managed_codex_support/readiness.rs"]
mod readiness;
mod turn_clock;
const MOCK: &str = r##"
use std::{env,io::{self,BufRead,Write}};
fn emit(text:&str){println!("{text}");io::stdout().flush().expect("flush");}
fn id(line:&str)->String {line.split_once("\"id\":").map(|(_,tail)|tail.trim_start().chars().take_while(char::is_ascii_digit).collect()).unwrap_or_else(||"1".into())}
fn claude(args:&[String]){
 let marker=match env::vars().find(|(key,_)|key.starts_with("LEGIONCODE_MANAGED_SPEC_MCP_")) {Some((name,token))=>{
   assert_eq!(args.len(),6,"{args:?}");
   assert_eq!((args[2].as_str(),args[4].as_str(),args[5].as_str()),("--mcp-config","--allowedTools","mcp__legion-planning"));
   assert!(args[3].starts_with(r#"{"mcpServers":{"legion-planning":{"#),"{}",args[3]);
   assert!(args[3].contains(&format!(r#"{{"Authorization":"Bearer ${{{name}}}"}}"#)),"{}",args[3]);
   assert!(args[3].contains(r#""alwaysLoad":true"#),"{}",args[3]);
   assert!(token.starts_with("legion-managed-spec-v1.") && !args.iter().any(|arg|arg.contains(&token)));
   eprintln!("Managed diagnostic: {token}");
   format!("Managed proof: {token}")
 },None=>{assert_eq!(args.len(),2);"No managed credentials".into()}};
 let mut line=String::new();
 io::stdin().read_line(&mut line).expect("prompt");
 emit(&format!(r#"{{"type":"assistant","message":{{"id":"m","role":"assistant","content":[{{"type":"text","text":"{marker}"}}]}}}}"#));
 if line.contains("FAIL_MANAGED"){emit(&format!(r#"{{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Managed explicit error: {marker}"}}"#));}
 else {emit(r#"{"type":"result","subtype":"success","is_error":false,"result":"done"}"#);}
}
fn main(){
 let args:Vec<_>=env::args().collect();
 if args[1]=="-p" {return claude(&args);}
 let config=args.iter().any(|arg|arg.starts_with("mcp_servers.legion-managed-spec-") && arg.contains(".url="));
 let credential=env::vars().find(|(key,_)|key.starts_with("LEGIONCODE_MANAGED_SPEC_MCP_"));
 let marker=match (config,credential) {(true,Some((name,token)))=>{
   assert!(args.iter().any(|arg|arg.contains(".bearer_token_env_var=") && arg.contains(&name)));
   assert!(!args.iter().any(|arg|arg.contains(&token)));
   assert!(token.starts_with("legion-managed-spec-v1."));
   eprintln!("Managed diagnostic: {token}");
   format!("Managed proof: {token}")
 },(false,None)=>{assert_eq!(args.len(),2);assert_eq!(args[1],"app-server");"No managed credentials".into()},_=>panic!("partial managed configuration")};
 for line in io::stdin().lock().lines().map_while(Result::ok){
   let request=id(&line);
   if line.contains("\"method\":\"initialize\""){emit(&format!(r#"{{"id":{request},"result":{{"userAgent":"fake-codex"}}}}"#));}
   else if line.contains("\"method\":\"thread/start\""){emit(&format!(r#"{{"id":{request},"result":{{"thread":{{"id":"native-fake-thread"}}}}}}"#));}
   else if line.contains("\"method\":\"turn/start\""){
     emit(&format!(r#"{{"method":"item/agentMessage/delta","params":{{"delta":"{marker}","itemId":"message","turnId":"turn"}}}}"#));
     if line.contains("FAIL_MANAGED"){emit(&format!(r#"{{"error":{{"message":"Managed explicit error: {marker}"}}}}"#));break;}
     if line.contains("EXCEED_OUTPUT_LIMIT") {
       let mut output=io::stdout().lock();
       if output.write_all(b"{\"method\":\"fixture/ignored\",\"params\":{\"padding\":\"").is_err(){return;}
       for _ in 0..16384 {if output.write_all(&[b'x';8192]).is_err(){return;}}
       if output.write_all(b"\"}}\n").is_err(){return;}
     }
     emit(r#"{"method":"turn/completed","params":{"turn":{"id":"turn","status":"completed"}}}"#);break;
   }
 }
}
"##;
#[tokio::test]
async fn native_codex_scopes_managed_spec_credentials_to_one_child_and_retires_them() -> TestResult
{
    scopes_credentials_to_one_child(ProviderDriverMode::CodexAppServer, "app-server").await
}
#[tokio::test]
async fn native_claude_scopes_managed_spec_credentials_to_one_child_and_retires_them() -> TestResult
{
    scopes_credentials_to_one_child(ProviderDriverMode::ClaudeStreamJson, "-p").await
}
async fn scopes_credentials_to_one_child(
    mode: fn(ProviderLaunchSpec) -> ProviderDriverMode,
    argument: &str,
) -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("repo");
    init_repo(&root)?;
    let binary = compile(temp.path())?;
    // Windows npm installs start Claude through a batch file, which must not mangle the JSON.
    let binary = if cfg!(windows) && argument == "-p" {
        let shim = temp.path().join("claude.cmd");
        std::fs::write(&shim, "@\"%~dp0mock_codex.exe\" %*\r\n")?;
        shim
    } else {
        binary
    };
    let codex_home = temp.path().join("codex-home");
    std::fs::create_dir(&codex_home)?;
    std::fs::write(
        codex_home.join("config.toml"),
        "synthetic-sentinel = true\n",
    )?;
    let store = SqliteStore::open_in_memory()?;
    create_project(
        store.connection(),
        &CreateProjectInput::new(root.to_string_lossy().as_ref()).with_project_id("project"),
    )?;
    store.connection().execute_batch("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Managed','spec','active','now','now'),('foreign-card','project','Foreign','plan','active','now','now'),('error-card','project','Error','spec','active','now','now');
      INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at) VALUES('stage','card','spec',1,'managed-launch','running',1,'mock-codex','model','approval-required','default','{}','managed','now','now'),('foreign-stage','foreign-card','plan',1,'foreign-launch','running',1,'mock-codex','model','approval-required','default','{}','foreign','now','now'),('error-stage','error-card','spec',1,'error-launch','running',1,'mock-codex','model','approval-required','default','{}','managed-error','now','now');")?;
    let db = Arc::new(Mutex::new(store.into_connection()));
    let orch = Arc::new(Orchestrator::new(Arc::clone(&db)));
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let broker = Arc::new(ManagedSpecMcp::for_listener(listener.local_addr()?).ok_or("loopback")?);
    note_signed_out_sender(&*db.lock().map_err(|_| "DB lock")?, &broker)?;
    let executor =
        RuntimeOutboxExecutor::new(Arc::clone(&orch)).with_managed_spec_mcp(Some(broker));
    executor.register_driver(
        "mock-codex",
        mode(ProviderLaunchSpec {
            executable: binary.to_string_lossy().into_owned(),
            args: vec![argument.into()],
            env: ["CODEX_HOME", "CLAUDE_CONFIG_DIR"]
                .map(|key| (key.into(), codex_home.to_string_lossy().into_owned()))
                .into(),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
    let worker = orch.manual_outbox_worker(
        executor.clone(),
        OutboxWorkerOptions {
            worker_id: "managed-codex".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    for thread in [
        "managed",
        "ordinary",
        "lease-fails",
        "foreign",
        "malformed-origin",
        "foreign-origin",
        "managed-error",
    ] {
        orch.dispatch_command(&create(thread)?, "2026-11-20T00:00:01.000Z")
            .await?;
        worker.drain().await?;
        turn_clock::assert_turn_times(&orch, &ThreadId::new(thread)?)?;
        let conn = db.lock().map_err(|_| "DB lock")?;
        let payload:String=conn.query_row("SELECT group_concat(payload_json,char(10)) FROM orchestration_events WHERE aggregate_kind='thread' AND stream_id=?1",[thread],|row|row.get(0))?;
        assert!(
            payload.contains(if thread.starts_with("managed") {
                "Managed proof: [redacted]"
            } else {
                "No managed credentials"
            }),
            "Expected scoped child marker missing: {thread}"
        );
        assert!(!payload.contains("legion-managed-spec-v1."));
        if thread == "managed-error" {
            assert!(payload.contains("Managed explicit error: Managed proof: [redacted]"));
        }
        assert_eq!(executor.non_acp_registry().active_count(), 0);
    }
    let conn = db.lock().map_err(|_| "DB lock")?;
    let (count,retired):(i64,i64)=conn.query_row("SELECT COUNT(*),COALESCE(SUM(revoked_at IS NOT NULL),0) FROM auth_sessions WHERE method='managed-spec-mcp'",[],|row|Ok((row.get(0)?,row.get(1)?)))?;
    assert_eq!((count, retired), (2, 2));
    assert_eq!(
        std::fs::read_to_string(codex_home.join("config.toml"))?,
        "synthetic-sentinel = true\n"
    );
    assert_eq!(std::fs::read_dir(codex_home)?.count(), 1);
    Ok(())
}
/// Records a chat message whose sender signs out before the turn, so its lease cannot be made.
fn note_signed_out_sender(conn: &rusqlite::Connection, broker: &ManagedSpecMcp) -> TestResult {
    let person = legion_persistence::auth_mutations::issue_scoped_session(
        conn,
        legion_persistence::auth_mutations::IssueSessionInput::default()
            .with_subject("person")
            .with_scopes(["orchestration:operate"]),
    )?
    .session_id;
    broker.chat_messages().note_chat_message(
        conn,
        Some("lease-fails"),
        "message-lease-fails",
        "person",
        &person,
    )?;
    conn.execute(
        "UPDATE auth_sessions SET revoked_at='2026-01-01T00:00:00Z' WHERE session_id=?1",
        [&person],
    )?;
    assert!(
        broker
            .chat_messages()
            .note_chat_message(conn, None, "later", "person", &person)
            .is_err()
    );
    Ok(())
}
fn init_repo(root: &Path) -> TestResult {
    std::fs::create_dir(root)?;
    for args in [
        vec!["init"],
        vec!["config", "user.email", "test@legion.local"],
        vec!["config", "user.name", "Legion fixture"],
    ] {
        assert!(
            std::process::Command::new("git")
                .current_dir(root)
                .args(args)
                .output()?
                .status
                .success()
        );
    }
    std::fs::write(root.join("README.md"), "Synthetic managed Codex fixture\n")?;
    for args in [vec!["add", "."], vec!["commit", "-m", "initial"]] {
        assert!(
            std::process::Command::new("git")
                .current_dir(root)
                .args(args)
                .output()?
                .status
                .success()
        );
    }
    Ok(())
}
fn compile(root: &Path) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let source = root.join("mock_codex.rs");
    let binary = root.join(format!("mock_codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source, MOCK)?;
    let output = std::process::Command::new("rustc")
        .arg(source)
        .arg("-o")
        .arg(&binary)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(binary)
}
fn create(thread: &str) -> Result<OrchestrationCommand, Box<dyn std::error::Error>> {
    Ok(OrchestrationCommand::ThreadCreate(ThreadCreateCommand {
        created_by: OrchestrationActor::User,
        creation_source: CreationSource::Web,
        command_id: CommandId::new(format!("create-{thread}"))?,
        thread_id: ThreadId::new(thread)?,
        project_id: ProjectId::new("project")?,
        title: "Synthetic turn".into(),
        model_selection: ModelSelection {
            instance_id: ProviderInstanceId::new("mock-codex")?,
            model: "model".into(),
            options: None,
        },
        runtime_mode: RuntimeMode::ApprovalRequired,
        interaction_mode: ProviderInteractionMode::Default,
        branch: None,
        worktree_path: None,
        link_origin: None,
        delegated_from: None,
        imported_native_thread: None,
        generate_title: None,
        initial_message: Some(InitialThreadMessage {
            message_id: MessageId::new(format!("message-{thread}"))?,
            text: if thread == "managed-error" {
                "FAIL_MANAGED"
            } else {
                "Inspect synthetic fixture"
            }
            .into(),
            attachments: vec![],
            context: None,
            title_seed: None,
            scheduled_task_id: None,
            sender_thread_id: None,
            workspace_strategy: None,
            output_schema: None,
        }),
        title_renamed: None,
        workflow_run: thread.ends_with("-origin").then(|| {
            legion_contracts::orchestration::WorkflowOrigin {
                environment_id: legion_contracts::ids::EnvironmentId::new("synthetic")
                    .expect("environment"),
                run_id: "unrelated-run".into(),
                workflow: if thread == "malformed-origin" {
                    ""
                } else {
                    "workflowBoard.spec"
                }
                .into(),
                step: "spec".into(),
            }
        }),
    }))
}

#[path = "managed_codex_support/output_limit.rs"]
mod output_limit;
