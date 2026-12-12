use super::{
    TestResult, compile_mock_rust_bin, dispatch_thread_turn, has_assistant_message_containing,
    make_orchestrator, worker_opts,
};
use legion_contracts::orchestration::{MessageDispatchCommand, OrchestrationCommand};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::ProviderDriverMode;

const CODEX: &str = r##"
use std::io::{self,BufRead};
fn main(){
    let mut resumed=false;
    for line in io::stdin().lock().lines().map_while(Result::ok){
        if line.contains("thread/start")||line.contains("thread/resume"){
            resumed=line.contains("thread/resume")&&line.contains("\"threadId\":\"old-id\"");
            println!("{}",r#"{"id":2,"result":{"thread":{"id":"old-id"}}}"#);
        }
        if line.contains("turn/start"){
            let ok=if line.contains("second"){if resumed{"resumed twice"}else{"lost session"}}else if resumed{"import restored"}else{"not imported"};
            println!(r#"{{"method":"item/agentMessage/delta","params":{{"delta":"{ok}","itemId":"i","turnId":"turn"}}}}"#);
            println!("{}",r#"{"method":"turn/completed","params":{"turn":{"id":"turn","status":"completed"}}}"#);
            break;
        }
    }
}
"##;

#[tokio::test]
async fn imported_conversation_resumes_on_initial_and_followup_turns() -> TestResult {
    let fx = make_orchestrator()?;
    let bin = compile_mock_rust_bin(fx.temp_dir.path(), "resume_codex", CODEX)?;
    fx.executor.register_driver(
        "codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: bin.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: None,
            env: std::collections::BTreeMap::new(),
            removed_env_keys: Vec::new(),
            cancel_behavior: "interrupt",
        }),
    );
    let tid = dispatch_thread_turn(&fx.orchestrator, "imported", "codex", "gpt-5", "first").await?;
    let worker = fx
        .orchestrator
        .manual_outbox_worker(fx.executor, worker_opts());
    worker.drain().await?;
    assert!(has_assistant_message_containing(
        &fx.db,
        &tid,
        "import restored"
    )?);
    let command: MessageDispatchCommand = serde_json::from_value(serde_json::json!({
        "createdBy":"user","creationSource":"web","commandId":"second-command","threadId":tid,"messageId":"second-msg","text":"second","attachments":[],"dispatchMode":{"type":"start_immediately"}
    }))?;
    fx.orchestrator
        .dispatch_command(
            &OrchestrationCommand::MessageDispatch(command),
            "2026-11-20T02:00:00.000Z",
        )
        .await?;
    worker.drain().await?;
    assert!(has_assistant_message_containing(
        &fx.db,
        &tid,
        "resumed twice"
    )?);
    Ok(())
}
