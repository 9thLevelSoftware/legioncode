use super::*;
use legion_contracts::orchestration::{OrchestrationCommand, ThreadCreateCommand};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::ProviderDriverMode;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[tokio::test]
async fn installed_codex_managed_mcp_transport_without_model_turn()
-> Result<(), Box<dyn std::error::Error>> {
    let Some(binary) = std::env::var_os("LEGION_TEST_CODEX_BINARY") else {
        eprintln!("Installed Codex transport unavailable: LEGION_TEST_CODEX_BINARY absent");
        return Ok(());
    };
    let evidence = PathBuf::from(
        std::env::var_os("LEGION_TEST_CODEX_TRANSPORT_EVIDENCE")
            .ok_or("evidence directory required")?,
    );
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("repo");
    std::fs::create_dir(&root)?;
    let home = temp.path().join("empty-codex-home");
    std::fs::create_dir(&home)?;
    let mut server = spawn_server(ServeConfig {
        base_dir: temp.path().to_path_buf(),
        base_dir_is_explicit: true,
        port: 0,
        host: Some("127.0.0.1".into()),
        mode: ServeMode::Web,
        no_browser: true,
        lan: false,
        static_dir: None,
        cwd: root.clone(),
    })
    .await?;
    server
        .outbox_worker
        .take()
        .ok_or("worker")?
        .shutdown()
        .await?;
    {
        let conn = server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "DB lock")?;
        create_project(
            &*conn,
            &CreateProjectInput::new(root.to_string_lossy().as_ref()).with_project_id("project"),
        )?;
        conn.execute_batch(r#"INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Synthetic transport','spec','active','now','now');
          INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at) VALUES('stage','card','spec',1,'transport-launch','running',1,'mock-codex','model','approval-required','default','{"type":"root"}','transport-thread','now','now');"#)?;
    }
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&server.orchestrator))
        .with_managed_spec_mcp(server.managed_test_broker.clone());
    let report = evidence.join("result.json");
    register_probe(&executor, &evidence, &home, &root, &binary, &report);
    let command: ThreadCreateCommand = serde_json::from_value(json!({
        "createdBy":"user","creationSource":"web","commandId":"transport-create","threadId":"transport-thread","projectId":"project","title":"Synthetic transport",
        "modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required","interactionMode":"default",
        "initialMessage":{"messageId":"transport-message","text":"Transport only; no model turn","attachments":[]}
    }))?;
    server
        .orchestrator
        .dispatch_command(
            &OrchestrationCommand::ThreadCreate(command),
            "2026-11-20T00:00:01.000Z",
        )
        .await?;
    server
        .orchestrator
        .manual_outbox_worker(
            executor,
            OutboxWorkerOptions {
                worker_id: "transport-proof".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        )
        .drain()
        .await?;
    let result: serde_json::Value = serde_json::from_slice(&std::fs::read(&report)?)?;
    verify_result(&result);
    eprintln!(
        "Redacted installed transport evidence: {}",
        report.display()
    );
    server.shutdown().await?;
    Ok(())
}

fn register_probe(
    executor: &RuntimeOutboxExecutor,
    evidence: &std::path::Path,
    home: &std::path::Path,
    root: &std::path::Path,
    binary: &std::ffi::OsStr,
    report: &std::path::Path,
) {
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: "python".into(),
            args: vec![
                "-X".into(),
                "utf8".into(),
                evidence.join("probe.py").to_string_lossy().into_owned(),
                "app-server".into(),
            ],
            env: BTreeMap::from([
                ("CODEX_HOME".into(), home.to_string_lossy().into_owned()),
                ("PROBE_ROOT".into(), root.to_string_lossy().into_owned()),
                (
                    "PROBE_CODEX_BINARY".into(),
                    binary.to_string_lossy().into_owned(),
                ),
                ("PROBE_REPORT".into(), report.to_string_lossy().into_owned()),
            ]),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
}

fn verify_result(result: &serde_json::Value) {
    assert_eq!(result["httpAuthorizedList"], 200, "{result}");
    assert_eq!(result["httpUnauthorizedList"], 401, "{result}");
    assert_eq!(result["httpBoundBrief"], true, "{result}");
    assert_eq!(result["modelTurnSent"], false);
    assert_eq!(result["installedInitialize"], true, "{result}");
    assert_eq!(
        result["installedStatus"]["result"]["data"][0]["runtimeStatus"], "connected",
        "{result}"
    );
    assert_eq!(
        result["installedStatus"]["result"]["data"][0]["authStatus"], "bearerToken",
        "{result}"
    );
    assert_eq!(
        result["installedRead"]["result"]["structuredContent"]["stageRunId"], "stage",
        "{result}"
    );
    assert_eq!(
        result["installedRead"]["result"]["structuredContent"]["proposalRequiresDelegation"], true,
        "{result}"
    );
}
