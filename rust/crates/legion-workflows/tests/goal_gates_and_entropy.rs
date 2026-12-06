#![forbid(unsafe_code)]
//! Tests for `HumanGateCategory` auto-`ask` suspension, JS `Legion.goal()`, and `workbench.entropyCleanup@1`.

use std::sync::{Arc, Mutex};

use legion_contracts::workbench::HumanGateCategory;
use legion_workflows::engine::WorkflowEngine;
use legion_workflows::js_boa::{BoaHost, BoaLoadOutcome};
use legion_workflows::schema::ensure_workflow_and_feedback_schema;
use legion_workflows::store::WorkflowStore;
use legion_workflows::traits::{
    AgentEnding, AgentInterruptOutcome, AgentInterruptTarget, AgentResult, AgentStartInput,
    AgentTurn, BoxFuture, UnavailableForgeDriver, WorkflowAgentDriver, WorkflowAgentError,
};
use legion_workflows::types::WorkflowRunStatus;
use legion_workflows::{
    GOAL_STATUS_COMPLETED, GOAL_STATUS_HUMAN_GATE_REJECTED, WORKFLOW_ENTROPY_CLEANUP_NAME,
    WORKFLOW_ENTROPY_CLEANUP_VERSION, builtin_stage_definitions, detect_human_gate_categories,
};
use rusqlite::Connection;
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn open_store() -> Result<WorkflowStore, Box<dyn std::error::Error>> {
    let conn = Arc::new(Mutex::new(Connection::open_in_memory()?));
    {
        let g = conn.lock().map_err(|_| "lock poisoned")?;
        ensure_workflow_and_feedback_schema(&g)?;
    }
    Ok(WorkflowStore::new(conn)?)
}

struct StubGoalAgent;

impl WorkflowAgentDriver for StubGoalAgent {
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
                reply: r#"{"patched":true}"#.to_owned(),
                output: None,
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

#[test]
fn classifies_blast_radius_human_gate_categories() {
    let cats = detect_human_gate_categories(
        &[
            "apps/server/src/auth/login.ts".to_owned(),
            "packages/billing/stripe.ts".to_owned(),
            ".harness/policy.json".to_owned(),
            "rust/migrations/004_drop_table.sql".to_owned(),
        ],
        &[],
    );
    assert_eq!(
        cats,
        vec![
            HumanGateCategory::Auth,
            HumanGateCategory::Payments,
            HumanGateCategory::Permissions,
            HumanGateCategory::DestructiveMigrations,
        ]
    );
}

#[tokio::test]
async fn js_goal_human_gates_suspend_and_resolve_approve_or_reject() -> TestResult {
    let dir = tempfile::tempdir()?;
    let js_src = r#"
Legion.workflow({
  name: "js_goal_gate",
  version: 1,
  run: (p) => Effect.gen(function* () {
    const res = yield* Legion.goal("sec_goal", {
      prompt: "Update auth token handler",
      skipPlanner: true,
      maxRepairs: 1,
      touchedPaths: [p.targetFile]
    });
    return res;
  })
});
"#;
    let entry = dir.path().join("goal.ts");
    std::fs::write(&entry, js_src)?;
    let BoaLoadOutcome::Loaded {
        definitions: js_defs,
        ..
    } = BoaHost::load_source(Some(dir.path()), &entry, "goal.ts", js_src)
    else {
        return Err("failed loading goal.ts in Boa".into());
    };

    let engine = WorkflowEngine::new(
        open_store()?,
        js_defs,
        Arc::new(StubGoalAgent),
        Arc::new(UnavailableForgeDriver),
        true,
    )?;

    let run_approve = engine
        .start(
            "js_goal_gate",
            json!({ "targetFile": "src/auth/token.ts" }),
            "gate-approve",
            None,
            None,
        )
        .await?;
    assert_eq!(
        engine.get(&run_approve)?.run.status,
        WorkflowRunStatus::Waiting
    );
    let qs = engine.questions()?;
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].name, "sec_goal/human_gate/0");

    engine
        .answer(
            &run_approve,
            "sec_goal/human_gate/0",
            json!({ "choice": "approve" }),
        )
        .await?;
    let approved_detail = engine.get(&run_approve)?;
    assert_eq!(approved_detail.run.status, WorkflowRunStatus::Completed);
    assert_eq!(
        approved_detail
            .run
            .result
            .as_ref()
            .and_then(|v| v.get("status")),
        Some(&json!(GOAL_STATUS_COMPLETED))
    );

    let run_reject = engine
        .start(
            "js_goal_gate",
            json!({ "targetFile": "src/payments/checkout.ts" }),
            "gate-reject",
            None,
            None,
        )
        .await?;
    engine
        .answer(
            &run_reject,
            "sec_goal/human_gate/0",
            json!({ "choice": "reject" }),
        )
        .await?;
    assert_eq!(
        engine
            .get(&run_reject)?
            .run
            .result
            .as_ref()
            .and_then(|v| v.get("status")),
        Some(&json!(GOAL_STATUS_HUMAN_GATE_REJECTED))
    );
    Ok(())
}

#[tokio::test]
async fn builtin_entropy_cleanup_suspends_for_proposal_review_and_never_auto_merges() -> TestResult
{
    let defs = builtin_stage_definitions();
    assert!(defs.iter().any(|d| {
        d.name == WORKFLOW_ENTROPY_CLEANUP_NAME && d.version == WORKFLOW_ENTROPY_CLEANUP_VERSION
    }));

    let engine = WorkflowEngine::new(
        open_store()?,
        defs,
        Arc::new(StubGoalAgent),
        Arc::new(UnavailableForgeDriver),
        true,
    )?;

    let clean_run = engine
        .start(
            WORKFLOW_ENTROPY_CLEANUP_NAME,
            json!({ "projectId": "proj-1", "driftDetected": false }),
            "entropy-clean",
            None,
            Some(WORKFLOW_ENTROPY_CLEANUP_VERSION),
        )
        .await?;
    assert_eq!(
        engine.get(&clean_run)?.run.status,
        WorkflowRunStatus::Completed
    );

    let drift_run = engine
        .start(
            WORKFLOW_ENTROPY_CLEANUP_NAME,
            json!({
                "projectId": "proj-1",
                "driftDetected": true,
                "findings": ["Dead export in utils.ts"],
                "proposedPatch": "--- a/utils.ts\n+++ b/utils.ts"
            }),
            "entropy-drift",
            None,
            Some(WORKFLOW_ENTROPY_CLEANUP_VERSION),
        )
        .await?;
    assert_eq!(
        engine.get(&drift_run)?.run.status,
        WorkflowRunStatus::Waiting
    );
    engine
        .answer(
            &drift_run,
            "entropy_cleanup_review",
            json!({ "choice": "approve_proposal" }),
        )
        .await?;
    let entropy_done = engine.get(&drift_run)?;
    assert_eq!(entropy_done.run.status, WorkflowRunStatus::Completed);
    assert_eq!(
        entropy_done
            .run
            .result
            .as_ref()
            .and_then(|v| v.get("proposalOnly")),
        Some(&json!(true))
    );
    assert_eq!(
        entropy_done
            .run
            .result
            .as_ref()
            .and_then(|v| v.get("autoMerged")),
        Some(&json!(false))
    );
    Ok(())
}
