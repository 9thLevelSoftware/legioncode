use super::{managed_codex_draft_tests, managed_codex_plan_draft_tests, *};
use legion_contracts::workflow_board::WorkflowBoardStageDraftAuthorizationInput;
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_providers::drivers::ProviderLaunchSpec;
use legion_server_runtime::{ProjectWorkflowBoardService, ProviderDriverMode};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const AUTH: &str = "I_AUTHORIZE_ONE_NATIVE_PLAN_MODEL_TURN";
const PREFLIGHT: &str = "NATIVE_PLAN_PREFLIGHT_NO_MODEL";

struct Run {
    python: String,
    binary: String,
    model: String,
    script: PathBuf,
    case: PathBuf,
    out: PathBuf,
    preflight: bool,
}
impl Run {
    fn requested() -> Result<Option<Self>> {
        let Ok(auth) = std::env::var("LEGION_TEST_NATIVE_PLAN_SEMANTIC_AUTHORIZATION") else {
            return Ok(None);
        };
        if auth != AUTH && auth != PREFLIGHT {
            return Err(
                "Explicit semantic or no-model preflight authorization does not match".into(),
            );
        }
        let value =
            |key| std::env::var(key).map_err(|_| format!("Required explicit semantic input {key}"));
        Ok(Some(Self {
            python: value("LEGION_TEST_NATIVE_PLAN_PYTHON")?,
            binary: value("LEGION_TEST_NATIVE_PLAN_CODEX_BINARY")?,
            model: value("LEGION_TEST_NATIVE_PLAN_SEMANTIC_MODEL")?,
            script: value("LEGION_TEST_NATIVE_PLAN_SEMANTIC_PROXY")?.into(),
            case: value("LEGION_TEST_NATIVE_PLAN_SEMANTIC_CASE")?.into(),
            out: value("LEGION_TEST_NATIVE_PLAN_SEMANTIC_OUT")?.into(),
            preflight: auth == PREFLIGHT,
        }))
    }
}

#[tokio::test]
async fn guarded_actual_model_native_plan_semantic_evidence() -> Result {
    let Some(mut run) = Run::requested()? else {
        eprintln!("Actual-model Plan semantics NOT RUN: explicit single-turn authorization absent");
        return Ok(());
    };
    let case = freeze_case(&mut run)?;
    let temp = tempfile::tempdir()?;
    let (server, human) = Box::pin(managed_codex_plan_draft_tests::prepare_server(
        temp.path(),
        "codex",
        std::ffi::OsStr::new(&run.python),
    ))
    .await?;
    let board = server.managed_test_board.as_ref().ok_or("native board")?;
    let broker = server.managed_test_broker.as_ref().ok_or("broker")?;
    let (card, input) = Box::pin(launch_case(board, &human.session_id, &case, temp.path())).await?;
    board
        .authorize_stage_draft(&input, &human.subject, &human.session_id, broker)
        .await?;
    let callback = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let executor = RuntimeOutboxExecutor::new(server.orchestrator.clone())
        .with_managed_spec_mcp(Some(broker.clone()));
    register(
        &executor,
        &run,
        &card,
        &format!("http://{}", callback.local_addr()?),
        temp.path(),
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
                worker_id: "explicit-plan-semantic".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        )
        .drain()
        .await?;
    if !revoked.is_finished() {
        revoked.abort();
        return Err("Semantic child ended without its authority-revocation milestone; inspect sanitized evidence before any retry".into());
    }
    revoked.await?.map_err(|error| error.to_string())?;
    let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    std::fs::write(
        run.out.join("native-plan.json"),
        serde_json::to_vec_pretty(&detail.plan)?,
    )?;
    let (approvals, non_todo) = {
        let conn = server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "DB lock")?;
        let approvals: u64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan'",
            [&card],
            |row| row.get(0),
        )?;
        let non_todo: u64 = conn.query_row(
            "SELECT count(*) FROM workflow_board_tasks WHERE card_id=?1 AND status!='todo'",
            [&card],
            |row| row.get(0),
        )?;
        (approvals, non_todo)
    };
    std::fs::write(
        run.out.join("native-summary.json"),
        serde_json::to_vec_pretty(&json!({"cardId":card,"stage":detail.summary.stage,
        "specDigest":input.expected_spec_digest,"planApprovals":approvals,"nonTodoTasks":non_todo,
        "semanticVerdict":"manualReviewRequired","scope":"Disposable native fixture only; no approval, Check or delivery"}))?,
    )?;
    assert_eq!(approvals, 0);
    assert_eq!(non_todo, 0);
    verify_semantic_report(&run)?;
    server.shutdown().await?;
    Ok(())
}

async fn launch_case(
    board: &ProjectWorkflowBoardService,
    session: &str,
    case: &Value,
    root: &Path,
) -> Result<(String, WorkflowBoardStageDraftAuthorizationInput)> {
    for directory in ["src", "tests"] {
        std::fs::create_dir(root.join("repo").join(directory))?;
    }
    for file in case["allowedFiles"].as_array().ok_or("allowed paths")? {
        let file = file.as_str().ok_or("relative path")?;
        if ![
            "src/banner.ts",
            "src/session.ts",
            "tests/banner.test.cjs",
            "tests/session.test.cjs",
        ]
        .contains(&file)
        {
            return Err("Unknown case path".into());
        }
        std::fs::write(
            root.join("repo").join(file),
            "// Planning fixture: implementation and tests are future work, not passing evidence.\n",
        )?;
    }
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"project","title":"Session timeout banner",
        "brief":case["brief"],"assistanceMode":"direct","sourceType":"idea","wireframesEnabled":false,
        "workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"mock-codex","model":"model"},"runtimeMode":"approval-required"}))?)?;
    let card = created.summary.card_id;
    let spec=board.update_spec(&serde_json::from_value(json!({"cardId":card,"expectedRevision":created.summary.revision,
        "brief":case["brief"],"acceptanceCriteria":case["criteria"],"constraints":["Planning only; no code, command, credential or external operation",
            "Use only src/banner.ts, src/session.ts, tests/banner.test.cjs and tests/session.test.cjs as task-owned files"]}))?).await?;
    let approved = board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":spec.revision,
        "expectedDigest":spec.spec_digest}))?,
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
    Ok((card.to_string(), input))
}

fn register(executor: &RuntimeOutboxExecutor, run: &Run, card: &str, callback: &str, root: &Path) {
    executor.register_driver(
        "mock-codex",
        ProviderDriverMode::CodexAppServer(ProviderLaunchSpec {
            executable: run.python.clone(),
            args: vec![
                "-X".into(),
                "utf8".into(),
                run.script.to_string_lossy().into_owned(),
                "app-server".into(),
            ],
            env: BTreeMap::from([
                ("PLAN_CARD".into(), card.into()),
                (
                    "PLAN_ROOT".into(),
                    root.join("repo").to_string_lossy().into_owned(),
                ),
                ("PLAN_CASE".into(), run.case.to_string_lossy().into_owned()),
                ("PLAN_OUT".into(), run.out.to_string_lossy().into_owned()),
                ("PLAN_MODEL".into(), run.model.clone()),
                ("PLAN_CODEX_BINARY".into(), run.binary.clone()),
                ("PLAN_REVOKE_URL".into(), callback.into()),
                (
                    "PLAN_SEMANTIC_AUTHORIZATION".into(),
                    if run.preflight {
                        PREFLIGHT.into()
                    } else {
                        AUTH.into()
                    },
                ),
            ]),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        }),
    );
}

fn freeze_case(run: &mut Run) -> Result<Value> {
    let bytes = std::fs::read(&run.case)?;
    let proxy = std::fs::read(&run.script)?;
    let policy = std::fs::read(
        run.script
            .parent()
            .ok_or("proxy parent")?
            .join("event_policy.py"),
    )?;
    if bytes.len() > 32768 || !run.script.is_file() || !Path::new(&run.binary).is_file() {
        return Err("Bounded explicit semantic fixture assets required".into());
    }
    if proxy.len() > 131_072
        || policy.len() > 32768
        || std::env::var("LEGION_TEST_NATIVE_PLAN_SEMANTIC_CASE_DIGEST")?
            != legion_workflows::sha256_prefixed(&bytes)
        || std::env::var("LEGION_TEST_NATIVE_PLAN_SEMANTIC_PROXY_DIGEST")?
            != legion_workflows::sha256_prefixed(&proxy)
        || std::env::var("LEGION_TEST_NATIVE_PLAN_SEMANTIC_POLICY_DIGEST")?
            != legion_workflows::sha256_prefixed(&policy)
    {
        return Err("Explicit reviewed semantic input digests differ".into());
    }
    let case: Value = serde_json::from_slice(&bytes)?;
    if case["caseId"] != "plan-brief-six-lenses-two-alternatives-disjoint-tasks" {
        return Err("Unexpected semantic case".into());
    }
    std::fs::create_dir(&run.out)?;
    run.script = run.out.join("frozen-proxy.py");
    run.case = run.out.join("frozen-case.json");
    std::fs::write(&run.script, proxy)?;
    std::fs::write(&run.case, bytes)?;
    std::fs::write(run.out.join("event_policy.py"), policy)?;
    Ok(case)
}

fn verify_semantic_report(run: &Run) -> Result {
    let report: Value = serde_json::from_slice(&std::fs::read(run.out.join("report.json"))?)?;
    if run.preflight {
        assert_eq!(report["modelTurnRequested"], false, "{report}");
        assert_eq!(report["modelTurnsStarted"], 0, "{report}");
        assert!(!run.out.join("model-turn-requested.json").exists());
        assert_eq!(report["preflightComplete"], true, "{report}");
        return Ok(());
    }
    assert_eq!(report["modelTurnsStarted"], 1, "{report}");
    assert_eq!(report["completed"], true, "{report}");
    assert_eq!(report["outOfScopeAttempt"], false, "{report}");
    assert!(
        report["successfulProposals"]
            .as_u64()
            .is_some_and(|n| n > 0),
        "{report}"
    );
    Ok(())
}
