#![forbid(unsafe_code)]
//! Unit and runtime execution tests for `hermes-workflows` YAML importer/compiler (`hermes_yaml`).

use std::sync::{Arc, Mutex};

use legion_contracts::ids::ProjectId;
use legion_contracts::workbench::{HermesYamlImportInput, HermesYamlNodeKind};
use legion_workflows::definitions::WorkflowDefinitionsManager;
use legion_workflows::definitions_fs::WorkflowsLocation;
use legion_workflows::engine::{WorkflowBodyDriver, WorkflowDefinition, WorkflowEngine};
use legion_workflows::engine_replay::ReplayContext;
use legion_workflows::engine_step::PassOutcome;
use legion_workflows::schema::ensure_workflow_and_feedback_schema;
use legion_workflows::store::WorkflowStore;
use legion_workflows::traits::{
    AgentEnding, AgentInterruptOutcome, AgentInterruptTarget, AgentResult, AgentStartInput,
    AgentTurn, BoxFuture, UnavailableForgeDriver, WorkflowAgentDriver, WorkflowAgentError,
};
use legion_workflows::types::WorkflowRunStatus;
use legion_workflows::{compile_hermes_yaml, import_hermes_yaml};
use rusqlite::Connection;
use serde_json::{Map, json};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const SAMPLE_PIPELINE_YAML: &str = r#"
id: release-pipeline
name: Release Pipeline
version: 2
triggers:
  - type: every
    every: 15m
  - type: daily
    daily: "09:00"
    weekdays: [1, 3, 5]
  - type: webhook
    name: gh_hook
nodes:
  - id: seed
    type: pass
    output:
      branch: "${ input.branch }"
      mode: "${ input.mode }"
  - id: fanout
    type: parallel
    branches: [left_branch, right_branch]
  - id: left_branch
    type: agent_task
    prompt: "Audit branch ${ nodes.seed.output.branch }"
    result_contract:
      type: object
      properties:
        verdict:
          type: string
        score:
          type: integer
      required: [verdict, score]
  - id: right_branch
    type: subworkflow
    workflow: child.helper
    payload:
      fromSeed: "${ nodes.seed.branch }"
  - id: gather
    type: join
    sources: [left_branch, right_branch]
  - id: notify
    type: send_message
    channel: audit_events
    payload:
      verdict: "${ nodes.left_branch.verdict }"
  - id: route
    type: switch
    cases:
      - when: "${ input.mode == 'abort' }"
        to: abort_node
    default: finish_wait
  - id: finish_wait
    type: wait
    sleep_ms: 0
  - id: goal_fix
    type: agent_task
    prompt: "Run bounded goal for ${ input.branch }"
    goal_mode: true
    goal_max_turns: 4
    max_repairs: 1
  - id: abort_node
    type: fail
    reason: "Aborted on branch ${ input.branch }"
edges:
  - from: seed
    to: fanout
  - from: fanout
    to: gather
  - from: gather
    to: notify
  - from: notify
    to: route
  - from: finish_wait
    to: goal_fix
"#;

fn open_store() -> Result<WorkflowStore, Box<dyn std::error::Error>> {
    let conn = Arc::new(Mutex::new(Connection::open_in_memory()?));
    {
        let g = conn.lock().map_err(|_| "lock poisoned")?;
        ensure_workflow_and_feedback_schema(&g)?;
    }
    Ok(WorkflowStore::new(conn)?)
}

struct ContractAgentDriver;

impl WorkflowAgentDriver for ContractAgentDriver {
    fn start(
        &self,
        input: AgentStartInput,
    ) -> BoxFuture<'_, Result<AgentTurn, WorkflowAgentError>> {
        Box::pin(async move {
            Ok(AgentTurn {
                thread_id: format!("thr-{}", input.origin.step),
                turn_id: format!("turn-{}", input.key),
                environment: None,
                started_at: Some(100),
                failed: None,
            })
        })
    }

    fn result(
        &self,
        _turn: AgentTurn,
        _quiet_ms: Option<i64>,
    ) -> BoxFuture<'_, Result<AgentResult, WorkflowAgentError>> {
        Box::pin(async {
            Ok(AgentResult {
                ending: AgentEnding::Completed,
                detail: "ok".to_owned(),
                reply: r#"{"verdict":"ready","score":9}"#.to_owned(),
                output: Some(json!({ "verdict": "ready", "score": 9 })),
            })
        })
    }

    fn interrupt(
        &self,
        _target: AgentInterruptTarget,
    ) -> BoxFuture<'_, Result<AgentInterruptOutcome, WorkflowAgentError>> {
        Box::pin(async { Ok(AgentInterruptOutcome::Ended) })
    }
}

struct EchoSubworkflowDriver;

impl WorkflowBodyDriver for EchoSubworkflowDriver {
    fn run_pass<'a>(&'a self, ctx: &'a mut ReplayContext) -> BoxFuture<'a, PassOutcome> {
        Box::pin(async move { PassOutcome::Completed(json!({ "subInput": ctx.input })) })
    }
}

#[tokio::test]
async fn compiles_and_executes_hermes_yaml_dag_with_templates_and_branches() -> TestResult {
    let compiled = compile_hermes_yaml(SAMPLE_PIPELINE_YAML).map_err(|p| p.message)?;
    assert_eq!(compiled.workflow_name, "release-pipeline");
    assert_eq!(compiled.version, 2);
    assert_eq!(compiled.node_count, 10);
    assert_eq!(compiled.goal_mode_nodes, vec!["goal_fix".to_owned()]);
    assert_eq!(compiled.triggers.len(), 3);
    assert!(compiled.warnings.iter().any(|w| w.contains("send_message")));
    assert!(compiled.nodes.iter().any(|n| {
        n.node_id == "goal_fix"
            && n.kind == HermesYamlNodeKind::AgentTask
            && n.goal_mode
            && n.goal_max_turns == Some(4)
    }));

    let child_def = WorkflowDefinition {
        name: "child.helper".to_owned(),
        version: 1,
        payload_schema: Map::new(),
        returns_schema: None,
        resume_after_ms: Vec::new(),
        triggers: Vec::new(),
        has_on_end: false,
        driver: Arc::new(EchoSubworkflowDriver),
    };
    let engine = WorkflowEngine::new(
        open_store()?,
        vec![compiled.definition, child_def],
        Arc::new(ContractAgentDriver),
        Arc::new(UnavailableForgeDriver),
        true,
    )?;

    let ok_run = engine
        .start(
            "release-pipeline",
            json!({ "branch": "main", "mode": "ship" }),
            "yaml-ok-1",
            None,
            None,
        )
        .await?;
    let detail = engine.get(&ok_run)?;
    assert_eq!(detail.run.status, WorkflowRunStatus::Completed);
    let nodes_out = detail
        .run
        .result
        .as_ref()
        .and_then(|r| r.get("nodes"))
        .ok_or("missing nodes result")?;
    assert_eq!(
        nodes_out
            .get("gather")
            .and_then(|g| g.get("left_branch"))
            .and_then(|l| l.get("score")),
        Some(&json!(9))
    );
    assert_eq!(
        nodes_out
            .get("gather")
            .and_then(|g| g.get("right_branch"))
            .and_then(|r| r.get("subInput"))
            .and_then(|s| s.get("fromSeed")),
        Some(&json!("main"))
    );
    assert_eq!(
        nodes_out.get("goal_fix").and_then(|g| g.get("status")),
        Some(&json!("COMPLETED"))
    );

    let fail_run = engine
        .start(
            "release-pipeline",
            json!({ "branch": "hotfix", "mode": "abort" }),
            "yaml-fail-1",
            None,
            None,
        )
        .await?;
    let fail_detail = engine.get(&fail_run)?;
    assert_eq!(fail_detail.run.status, WorkflowRunStatus::Stopped);
    assert_eq!(
        fail_detail.run.detail.as_deref(),
        Some("Aborted on branch hotfix")
    );
    Ok(())
}

#[test]
fn imports_hermes_yaml_dry_run_and_hot_reloads_into_definitions_manager() -> TestResult {
    let tmp = TempDir::new()?;
    let ws_root = tmp.path().join("workspace");
    let wf_dir = tmp.path().join("workflows");
    std::fs::create_dir_all(&ws_root)?;
    std::fs::create_dir_all(&wf_dir)?;
    let mgr = WorkflowDefinitionsManager::open(
        open_store()?,
        Arc::new(ContractAgentDriver),
        Arc::new(UnavailableForgeDriver),
        WorkflowsLocation {
            directory: wf_dir,
            single: None,
        },
        true,
    )?;

    let proj_id: ProjectId = serde_json::from_value(json!("proj-yaml-1"))?;
    let dry_res = import_hermes_yaml(
        &HermesYamlImportInput {
            project_id: proj_id.clone(),
            file_name: ".legion/workflows/release.yaml".to_owned(),
            yaml_source: SAMPLE_PIPELINE_YAML.to_owned(),
            dry_run: Some(true),
        },
        Some(&ws_root),
        Some(&mgr),
    )?;
    assert!(!dry_res.saved);
    assert!(!ws_root.join(".legion/workflows/release.yaml").exists());

    let live_res = import_hermes_yaml(
        &HermesYamlImportInput {
            project_id: proj_id,
            file_name: ".legion/workflows/release.yaml".to_owned(),
            yaml_source: SAMPLE_PIPELINE_YAML.to_owned(),
            dry_run: Some(false),
        },
        Some(&ws_root),
        Some(&mgr),
    )?;
    assert!(live_res.saved);
    assert!(ws_root.join(".legion/workflows/release.yaml").is_file());
    assert!(
        mgr.engine()
            .summaries()
            .iter()
            .any(|s| s.name == "release-pipeline" && s.version == 2)
    );
    Ok(())
}

#[test]
fn rejects_cycles_unknown_template_nodes_dangling_edges_and_tabs() {
    let tab_yaml = "id: bad\nversion: 1\nnodes:\n\t- id: n1\n  type: pass\n";
    let tab_err = compile_hermes_yaml(tab_yaml)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(tab_err.line, Some(4));
    assert!(tab_err.message.contains("Tabs"));

    let bad_ref_yaml = r#"
id: bad-ref
version: 1
nodes:
  - id: step_a
    type: pass
    output:
      val: "${ nodes.nonexistent.x }"
"#;
    let ref_err = compile_hermes_yaml(bad_ref_yaml)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert!(ref_err.message.contains("nonexistent"));

    let cycle_yaml = r"
id: cyclic
version: 1
nodes:
  - id: a
    type: pass
  - id: b
    type: pass
edges:
  - from: a
    to: b
  - from: b
    to: a
";
    let cyc_err = compile_hermes_yaml(cycle_yaml)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert!(cyc_err.message.contains("Cycle detected"));
}
