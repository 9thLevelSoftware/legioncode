use super::{managed_codex_draft_tests, *};
use legion_contracts::{
    ids::WorkflowCardId, workflow_board::WorkflowBoardStageDraftAuthorizationInput,
};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session};
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::{ProjectWorkflowBoardService, ProviderDriverMode};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[tokio::test]
async fn native_plan_grant_routes_real_codex_http_draft_without_approval_or_paid_model() -> Result {
    let Some(python) = std::env::var_os("LEGION_TEST_NATIVE_PLAN_PYTHON") else {
        eprintln!("Native Plan HTTP proof unavailable: explicit Python fixture executable absent");
        return Ok(());
    };
    Box::pin(prove_native_plan(&python, None)).await
}

#[tokio::test]
async fn installed_codex_lists_and_reads_exact_native_plan_without_model_turn() -> Result {
    let Some(binary) = std::env::var_os("LEGION_TEST_NATIVE_PLAN_CODEX_BINARY") else {
        eprintln!("Installed native Plan read proof unavailable: explicit Codex binary absent");
        return Ok(());
    };
    let python = std::env::var_os("LEGION_TEST_NATIVE_PLAN_PYTHON")
        .ok_or("Explicit Python fixture executable required")?;
    Box::pin(prove_native_plan(&python, Some(Path::new(&binary)))).await
}

async fn prove_native_plan(python: &std::ffi::OsStr, codex: Option<&Path>) -> Result {
    let temp = tempfile::tempdir()?;
    let (server, human) = Box::pin(prepare_server(temp.path(), "codex", python)).await?;
    let board = server.managed_test_board.as_ref().ok_or("native board")?;
    let broker = server.managed_test_broker.as_ref().ok_or("broker")?;
    let (card, input) = Box::pin(launch_native_plan(board, &human.session_id)).await?;
    let unavailable = board
        .get_stage_draft_authorization(&input, &human.subject, &human.session_id, broker)
        .await?;
    assert_eq!(unavailable.spec_digest, input.expected_spec_digest);
    assert!(unavailable.spec_approval_id.is_some());
    let mut old = input.clone();
    old.stage = legion_contracts::workflow_board::WorkflowBoardStageDraftStage::Spec;
    old.expected_spec_digest = None;
    assert!(
        board
            .authorize_stage_draft(&old, &human.subject, &human.session_id, broker)
            .await
            .is_err()
    );
    let grant = board
        .authorize_stage_draft(&input, &human.subject, &human.session_id, broker)
        .await?;
    assert_eq!(grant.allowed_proposal_kinds, ["plan"]);
    let callback = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let report = temp.path().join("plan-report.json");
    let script = temp.path().join("plan-probe.py");
    std::fs::write(&script, include_str!("managed_codex_plan_probe.py"))?;
    let executor = RuntimeOutboxExecutor::new(server.orchestrator.clone())
        .with_managed_spec_mcp(Some(broker.clone()));
    let installed = codex.map(|binary| InstalledCodex {
        binary,
        home: temp.path().join("empty-codex-home"),
        root: temp.path().join("repo"),
    });
    if let Some(installed) = &installed {
        std::fs::create_dir(&installed.home)?;
    }
    register(
        &executor,
        python,
        &script,
        &report,
        card.as_str(),
        &format!("http://{}", callback.local_addr()?),
        installed.as_ref(),
    );
    let revoked = tokio::spawn(managed_codex_draft_tests::revoke_on_request(
        callback,
        server.orchestrator.clone(),
        human.session_id,
    ));
    server
        .orchestrator
        .manual_outbox_worker(
            executor,
            OutboxWorkerOptions {
                worker_id: "native-plan-http".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        )
        .drain()
        .await?;
    if !revoked.is_finished() {
        revoked.abort();
        return Err(format!(
            "Plan probe did not reach revocation milestone: {}",
            std::fs::read_to_string(&report).unwrap_or_default()
        )
        .into());
    }
    revoked.await?.map_err(|error| error.to_string())?;
    let result: serde_json::Value = serde_json::from_slice(&std::fs::read(&report)?)?;
    verify_result(&result, codex.is_some());
    verify_state(&server, &card, &input, codex.is_none())?;
    server.shutdown().await?;
    Ok(())
}

fn verify_result(result: &serde_json::Value, installed: bool) {
    for field in [
        "planOnlySchema",
        "missingBearerDenied",
        "boundPlanScope",
        "briefExplainsRoute",
        "wrongStageDenied",
        "foreignCardDenied",
        "missingRevisionDenied",
        "taskStatusDenied",
        "humanApprovalDenied",
        "nestedPlanDenied",
        "revokedParentDenied",
    ] {
        assert_eq!(result[field], true, "{field}: {result}");
    }
    for field in if installed {
        &[
            "installedInitialize",
            "installedConnected",
            "installedPlanOnlySchema",
            "installedBoundPlanRead",
            "installedNoModelTurn",
        ][..]
    } else {
        &["draftSaved", "staleRevisionDenied", "revisionAdvanced"][..]
    } {
        assert_eq!(result[field], true, "{field}: {result}");
    }
    assert_eq!(result["paidModel"], false);
}

struct InstalledCodex<'a> {
    binary: &'a Path,
    home: std::path::PathBuf,
    root: std::path::PathBuf,
}

pub(super) async fn prepare_server(
    root: &Path,
    driver: &str,
    python: &std::ffi::OsStr,
) -> Result<(
    RunningServer,
    legion_persistence::auth_mutations::IssuedSession,
)> {
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(root, false, true);
    std::fs::create_dir_all(paths.settings_path.parent().ok_or("settings parent")?)?;
    std::fs::write(
        &paths.settings_path,
        serde_json::to_vec(&json!({"workflowsEnabled":true,"providerInstances":{
        "mock-codex":{"driver":driver,"config":{"binaryPath":python.to_string_lossy()}}}}))?,
    )?;
    let server = Box::pin(managed_codex_draft_tests::fixture(root)).await?;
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
                .with_subject("plan-owner")
                .with_scopes(["orchestration:operate"]),
        )?
    };
    Ok((server, human))
}

async fn launch_native_plan(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<(WorkflowCardId, WorkflowBoardStageDraftAuthorizationInput)> {
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"project","title":"Native Plan draft proof",
        "brief":"Reviewable implementation plan","assistanceMode":"direct","sourceType":"idea","wireframesEnabled":false,
        "workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required"}))?)?;
    let card = created.summary.card_id;
    let spec=board.update_spec(&serde_json::from_value(json!({"cardId":card,"expectedRevision":created.summary.revision,
        "brief":"The current output remains reviewable","acceptanceCriteria":[{"id":"AC-01","text":"Current output is inspected"}]}))?).await?;
    let approved = board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":card,
        "expectedRevision":spec.revision,"expectedDigest":spec.spec_digest}))?,
            "plan-owner",
            session,
        )
        .await?;
    let launch=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":approved.revision,"stage":"plan",
        "modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required",
        "interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    let input = serde_json::from_value(
        json!({"stage":"plan","expectedSpecDigest":spec.spec_digest,"projectId":"project","cardId":card,
        "stageRunId":launch.stage_run_id,"threadId":launch.thread_id,"expectedRevision":launch.revision}),
    )?;
    Ok((card, input))
}

fn register(
    executor: &RuntimeOutboxExecutor,
    python: &std::ffi::OsStr,
    script: &Path,
    report: &Path,
    card: &str,
    callback: &str,
    installed: Option<&InstalledCodex<'_>>,
) {
    let mut environment = BTreeMap::from([
        ("PLAN_CARD".into(), card.into()),
        ("PLAN_REPORT".into(), report.to_string_lossy().into_owned()),
        ("PLAN_REVOKE_URL".into(), callback.into()),
    ]);
    if let Some(installed) = installed {
        environment.extend([
            (
                "PLAN_CODEX_BINARY".into(),
                installed.binary.to_string_lossy().into_owned(),
            ),
            (
                "CODEX_HOME".into(),
                installed.home.to_string_lossy().into_owned(),
            ),
            (
                "PLAN_ROOT".into(),
                installed.root.to_string_lossy().into_owned(),
            ),
        ]);
    }
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: python.to_string_lossy().into_owned(),
            args: vec![
                "-X".into(),
                "utf8".into(),
                script.to_string_lossy().into_owned(),
                "app-server".into(),
            ],
            env: environment,
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
}

fn verify_state(
    server: &RunningServer,
    card: &WorkflowCardId,
    input: &WorkflowBoardStageDraftAuthorizationInput,
    draft_saved: bool,
) -> Result {
    let conn = server
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "DB lock")?;
    let (stage,spec,plan_approvals,tasks,status):(String,String,u64,u64,Option<String>)=conn.query_row(
        "SELECT card.stage,card.spec_digest,(SELECT count(*) FROM workflow_board_approvals a WHERE a.card_id=card.card_id AND gate='plan'),(SELECT count(*) FROM workflow_board_tasks t WHERE t.card_id=card.card_id),(SELECT status FROM workflow_board_tasks t WHERE t.card_id=card.card_id AND task_id='native-task') FROM workflow_board_cards card WHERE card_id=?1",[card.as_str()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    assert_eq!(stage, "plan");
    assert_eq!(Some(spec), input.expected_spec_digest);
    assert_eq!(plan_approvals, 0);
    assert_eq!(tasks, u64::from(draft_saved));
    assert_eq!(status.as_deref(), draft_saved.then_some("todo"));
    assert_eq!(conn.query_row("SELECT count(*) FROM auth_sessions WHERE method='native-stage-draft-mcp' AND revoked_at IS NULL",[],|row|row.get::<_,u64>(0))?,0);
    Ok(())
}
