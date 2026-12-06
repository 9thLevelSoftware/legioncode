use super::*;
use legion_contracts::{
    orchestration::{OrchestrationCommand, ThreadCreateCommand},
    workflow_board::WorkflowBoardStageDraftAuthorizationInput,
};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    project_store::{CreateProjectInput, create_project},
};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::{ProjectWorkflowBoardService, ProviderDriverMode};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) async fn revoke_on_request(
    callback: tokio::net::TcpListener,
    orch: Arc<Orchestrator>,
    parent: String,
) -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (mut socket, _) = callback.accept().await?;
    let mut request = [0u8; 4096];
    if socket.read(&mut request).await? == 0 {
        return Err("Missing callback request".into());
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "DB lock")?;
        legion_persistence::auth_mutations::revoke_session(&conn, &parent)?;
    }
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await?;
    Ok(())
}

#[tokio::test]
async fn explicit_native_draft_grant_routes_http_proposals_and_revocation() -> Result {
    let Some(evidence) = std::env::var_os("LEGION_TEST_CODEX_TRANSPORT_EVIDENCE") else {
        eprintln!("Native draft routed proof unavailable: external fixture not configured");
        return Ok(());
    };
    let evidence = PathBuf::from(evidence);
    let temp = tempfile::tempdir()?;
    let server = fixture(temp.path()).await?;
    let broker = server.managed_test_broker.as_ref().ok_or("broker")?;
    let executor = RuntimeOutboxExecutor::new(Arc::clone(&server.orchestrator))
        .with_managed_spec_mcp(Some(Arc::clone(broker)));
    let human = {
        let conn = server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "DB lock")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default()
                .with_subject("draft-owner")
                .with_scopes(["orchestration:operate"]),
        )?
    };
    let callback = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let report = evidence.join("draft-result.json");
    register(
        &executor,
        &evidence,
        &report,
        &format!("http://{}", callback.local_addr()?),
    );
    let command: ThreadCreateCommand = serde_json::from_value(
        json!({"createdBy":"user","creationSource":"web","commandId":"draft-create","threadId":"thread","projectId":"project","title":"Synthetic draft","modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required","interactionMode":"default","initialMessage":{"messageId":"draft-message","text":"Native HTTP draft proof","attachments":[]}}),
    )?;
    server
        .orchestrator
        .dispatch_command(
            &OrchestrationCommand::ThreadCreate(command),
            "2026-11-20T00:00:01.000Z",
        )
        .await?;
    let board = ProjectWorkflowBoardService::new(
        Arc::clone(&server.orchestrator),
        server.paths.worktrees_dir.clone(),
        Some(server.paths.settings_path.clone()),
        server.environment_id.clone(),
        None,
    );
    let input: WorkflowBoardStageDraftAuthorizationInput = serde_json::from_value(
        json!({"projectId":"project","cardId":"card","stageRunId":"stage","threadId":"thread","expectedRevision":1}),
    )?;
    authorize_supported(&board, &input, &human, broker, &server.paths.settings_path).await?;
    let orch = Arc::clone(&server.orchestrator);
    let parent = human.session_id.clone();
    let revoked = tokio::spawn(revoke_on_request(callback, orch, parent));
    server
        .orchestrator
        .manual_outbox_worker(
            executor,
            OutboxWorkerOptions {
                worker_id: "native-draft-proof".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        )
        .drain()
        .await?;
    if !revoked.is_finished() {
        revoked.abort();
        return Err(format!(
            "Draft subprocess ended before revocation milestone: {}",
            std::fs::read_to_string(&report).unwrap_or_default()
        )
        .into());
    }
    revoked.await?.map_err(|error| error.to_string())?;
    let result: serde_json::Value = serde_json::from_slice(&std::fs::read(&report)?)?;
    verify(&result);
    verify_native_state(&server.orchestrator)?;
    eprintln!("Redacted native draft proof: {}", report.display());
    server.shutdown().await?;
    Ok(())
}
pub(super) async fn fixture(root: &Path) -> Result<RunningServer> {
    let workspace = root.join("repo");
    std::fs::create_dir(&workspace)?;
    let mut server = spawn_server(ServeConfig {
        base_dir: root.into(),
        base_dir_is_explicit: true,
        port: 0,
        host: Some("127.0.0.1".into()),
        mode: ServeMode::Web,
        no_browser: true,
        lan: false,
        static_dir: None,
        cwd: workspace.clone(),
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
            &CreateProjectInput::new(workspace.to_string_lossy().as_ref())
                .with_project_id("project"),
        )?;
        conn.execute_batch(r#"INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','project','Synthetic draft','spec','active','now','now'); INSERT INTO workflow_board_stage_runs(id,card_id,stage,attempt,stable_launch_key,status,card_revision,provider_instance_id,model,runtime_mode,interaction_mode,workspace_strategy_json,thread_id,created_at,updated_at) VALUES('stage','card','spec',1,'draft-launch','running',1,'mock-codex','model','approval-required','default','{"type":"root"}','thread','now','now');"#)?;
    }
    Ok(server)
}
fn register(executor: &RuntimeOutboxExecutor, evidence: &Path, report: &Path, callback: &str) {
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: "python".into(),
            args: vec![
                "-X".into(),
                "utf8".into(),
                evidence
                    .join("draft_probe.py")
                    .to_string_lossy()
                    .into_owned(),
                "app-server".into(),
            ],
            env: BTreeMap::from([
                ("PROBE_REPORT".into(), report.to_string_lossy().into_owned()),
                ("PROBE_REVOCATION_URL".into(), callback.into()),
            ]),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
}
fn verify(result: &serde_json::Value) {
    for key in [
        "missingBearerDenied",
        "separateDraftScope",
        "advertisedDraftScope",
        "missingRevisionDenied",
        "foreignCardDenied",
        "exploreDenied",
        "planDenied",
        "humanApprovalDenied",
        "specPassed",
        "staleRevisionDenied",
        "challengePassed",
        "challengeResolveDenied",
        "revokedParentDenied",
    ] {
        assert_eq!(result[key], true, "{key}: {result}");
    }
    assert_eq!(result["modelTurnSent"], false);
}

fn verify_native_state(orchestrator: &Orchestrator) -> Result {
    let conn = orchestrator.sink().db().lock().map_err(|_| "DB lock")?;
    let (revision,title,approvals):(i64,String,i64)=conn.query_row("SELECT revision,brief,(SELECT COUNT(*) FROM workflow_board_approvals WHERE card_id='card') FROM workflow_board_cards WHERE card_id='card'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    assert_eq!(revision, 3);
    assert_eq!(title, "Exact authorized synthetic Spec");
    assert_eq!(approvals, 0);
    drop(conn);
    Ok(())
}

async fn authorize_supported(
    board: &ProjectWorkflowBoardService,
    input: &WorkflowBoardStageDraftAuthorizationInput,
    human: &legion_persistence::auth_mutations::IssuedSession,
    broker: &ManagedSpecMcp,
    settings: &Path,
) -> Result {
    assert!(
        board
            .authorize_stage_draft(input, "thread:thread", &human.session_id, broker)
            .await
            .is_err()
    );
    std::fs::write(
        settings,
        serde_json::to_vec(&json!({"providerInstances":{"mock-codex":{"driver":"devReplay"}}}))?,
    )?;
    assert!(
        board
            .authorize_stage_draft(input, &human.subject, &human.session_id, broker)
            .await
            .is_err()
    );
    std::fs::write(
        settings,
        serde_json::to_vec(
            &json!({"providerInstances":{"mock-codex":{"driver":"codex","config":{"binaryPath":"python"}}}}),
        )?,
    )?;
    let view = board
        .authorize_stage_draft(input, &human.subject, &human.session_id, broker)
        .await?;
    assert_eq!(view.allowed_proposal_kinds, ["spec", "challenge"]);
    Ok(())
}
