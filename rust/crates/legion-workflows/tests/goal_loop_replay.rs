#![forbid(unsafe_code)]
//! Replay and repair-limit tests for bounded `Planner -> Generator -> Evaluator` `GoalLoop`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use legion_workflows::engine::{WorkflowBodyDriver, WorkflowDefinition, WorkflowEngine};
use legion_workflows::engine_replay::ReplayContext;
use legion_workflows::engine_step::{PassControl, PassOutcome};
use legion_workflows::journal::WorkflowJournal;
use legion_workflows::schema::ensure_workflow_and_feedback_schema;
use legion_workflows::store::WorkflowStore;
use legion_workflows::traits::{
    AgentEnding, AgentInterruptOutcome, AgentInterruptTarget, AgentResult, AgentStartInput,
    AgentTurn, BoxFuture, UnavailableForgeDriver, WorkflowAgentDriver, WorkflowAgentError,
};
use legion_workflows::types::WorkflowRunStatus;
use legion_workflows::{
    ComputationalSensorSpec, GOAL_STATUS_COMPLETED, GOAL_STATUS_REPAIR_LIMIT_REACHED,
    GoalLoopOptions, GoalSensorRunner, SensorEvalResult, list_goal_loop_cursors,
    rewind_goal_loop_to_cursor,
};
use rusqlite::Connection;
use serde_json::{Map, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn open_store_and_journal() -> Result<(WorkflowStore, WorkflowJournal), Box<dyn std::error::Error>>
{
    let conn = Arc::new(Mutex::new(Connection::open_in_memory()?));
    {
        let g = conn.lock().map_err(|_| "lock poisoned")?;
        ensure_workflow_and_feedback_schema(&g)?;
    }
    let store = WorkflowStore::new(Arc::clone(&conn))?;
    let journal = WorkflowJournal::new(conn);
    Ok((store, journal))
}

#[derive(Default)]
struct ScriptedGoalAgentDriver {
    starts: AtomicUsize,
    evaluator_calls: AtomicUsize,
    prompts_seen: Mutex<Vec<(String, String)>>,
}

impl WorkflowAgentDriver for ScriptedGoalAgentDriver {
    fn start(
        &self,
        input: AgentStartInput,
    ) -> BoxFuture<'_, Result<AgentTurn, WorkflowAgentError>> {
        Box::pin(async move {
            let n = self.starts.fetch_add(1, Ordering::SeqCst) + 1;
            if input.origin.step.contains("/evaluator/") {
                self.evaluator_calls.fetch_add(1, Ordering::SeqCst);
            }
            if let Ok(mut g) = self.prompts_seen.lock() {
                g.push((input.origin.step.clone(), input.prompt.clone()));
            }
            Ok(AgentTurn {
                thread_id: format!("thr-{n}"),
                turn_id: format!("turn-{n}:{}", input.origin.step),
                environment: None,
                started_at: Some(1_000),
                failed: None,
            })
        })
    }

    fn result(
        &self,
        turn: AgentTurn,
        _quiet_ms: Option<i64>,
    ) -> BoxFuture<'_, Result<AgentResult, WorkflowAgentError>> {
        Box::pin(async move {
            let step = turn.turn_id.split(':').nth(1).unwrap_or("");
            let reply = if step.ends_with("/planner") {
                json!({
                    "plan": "1. Edit target\n2. Verify",
                    "checkpointRef": "refs/legion/checkpoints/cp-plan-0"
                })
                .to_string()
            } else if step.contains("/evaluator/") {
                json!({
                    "passed": true,
                    "summary": "All acceptance criteria satisfied.",
                    "checkpointRef": "refs/legion/checkpoints/cp-eval-1"
                })
                .to_string()
            } else {
                json!({
                    "patched": true,
                    "step": step,
                    "checkpointRef": format!("refs/legion/checkpoints/cp-{step}")
                })
                .to_string()
            };
            Ok(AgentResult {
                ending: AgentEnding::Completed,
                detail: "ok".to_owned(),
                reply,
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

struct NativeGoalDriver {
    opts: GoalLoopOptions,
    fail_until_attempt: u32,
}

impl WorkflowBodyDriver for NativeGoalDriver {
    fn run_pass<'a>(&'a self, ctx: &'a mut ReplayContext) -> BoxFuture<'a, PassOutcome> {
        Box::pin(async move {
            let threshold = self.fail_until_attempt;
            let runner: Box<GoalSensorRunner> = Box::new(move |spec, attempt, _gen_out| {
                let sid = spec.sensor_id.clone();
                Box::pin(async move {
                    if attempt < threshold {
                        Ok(SensorEvalResult {
                            sensor_id: sid,
                            passed: false,
                            raw_output: format!(
                                "src/loop_target.ts({},4): error TS2322: Attempt {attempt} mismatch.",
                                attempt + 10
                            ),
                            touched_paths: Vec::new(),
                            checkpoint_ref: Some(format!(
                                "refs/legion/checkpoints/cp-sensor-{attempt}"
                            )),
                        })
                    } else {
                        Ok(SensorEvalResult {
                            sensor_id: sid,
                            passed: true,
                            raw_output: String::new(),
                            touched_paths: Vec::new(),
                            checkpoint_ref: Some(format!(
                                "refs/legion/checkpoints/cp-sensor-{attempt}"
                            )),
                        })
                    }
                })
            });
            match ctx
                .goal_loop_with_sensors("bounded_goal", &self.opts, Some(runner.as_ref()))
                .await
            {
                Ok(outcome) => {
                    let val = serde_json::to_value(outcome).unwrap_or_default();
                    PassOutcome::Completed(val)
                }
                Err(PassControl::Suspend) => PassOutcome::Suspended,
                Err(PassControl::Stop { skipped, reason }) => {
                    PassOutcome::Stopped { skipped, reason }
                }
                Err(PassControl::Fault(err)) => PassOutcome::Faulted(err),
            }
        })
    }
}

#[tokio::test]
async fn sensors_precede_evaluator_feed_do_instead_repairs_and_record_checkpoint_cursors()
-> TestResult {
    let (store, journal) = open_store_and_journal()?;
    let agents = Arc::new(ScriptedGoalAgentDriver::default());
    let opts = GoalLoopOptions {
        goal_prompt: "Implement typed loop handler".to_owned(),
        planner_prompt: None,
        evaluator_prompt: Some("Verify clean architecture and tests.".to_owned()),
        skip_planner: false,
        max_repairs: 2,
        max_turns: 8,
        computational_sensors: vec![ComputationalSensorSpec {
            sensor_id: "tsgo".to_owned(),
            label: Some("Typecheck".to_owned()),
            argv: Vec::new(),
            tool_hint: Some("tsc".to_owned()),
        }],
        human_gate_categories: Vec::new(),
        touched_paths: vec!["src/loop_target.ts".to_owned()],
        checkpoint_ref: Some("refs/legion/checkpoints/cp-base".to_owned()),
        output_schema: None,
        evaluator_schema: None,
        pause_on_repair_limit: false,
        model: None,
        project: None,
        environment: None,
        launch: None,
        timeout_ms: None,
    };
    let def = WorkflowDefinition {
        name: "goal.repair_ok".to_owned(),
        version: 1,
        payload_schema: Map::new(),
        returns_schema: None,
        resume_after_ms: Vec::new(),
        triggers: Vec::new(),
        has_on_end: false,
        driver: Arc::new(NativeGoalDriver {
            opts,
            fail_until_attempt: 1,
        }),
    };
    let engine = WorkflowEngine::new(
        store,
        vec![def],
        agents.clone(),
        Arc::new(UnavailableForgeDriver),
        true,
    )?;
    let run_id = engine
        .start("goal.repair_ok", json!({}), "g-ok-1", None, None)
        .await?;
    let detail = engine.get(&run_id)?;
    assert_eq!(detail.run.status, WorkflowRunStatus::Completed);
    let res = detail.run.result.ok_or("missing result")?;
    assert_eq!(res.get("status"), Some(&json!(GOAL_STATUS_COMPLETED)));
    assert_eq!(res.get("repairsUsed"), Some(&json!(1)));
    assert_eq!(agents.evaluator_calls.load(Ordering::SeqCst), 1);

    let prompts = agents.prompts_seen.lock().map_err(|_| "lock")?;
    let gen1_prompt = prompts
        .iter()
        .find(|(step, _)| step == "bounded_goal/generator/1")
        .map(|(_, p)| p.as_str())
        .ok_or("missing generator/1 prompt")?;
    assert!(gen1_prompt.contains("`src/loop_target.ts:10` (`TS2322`)"));
    assert!(gen1_prompt.contains("**Do instead:**"));

    let cursors = list_goal_loop_cursors(&journal, &run_id, Some("bounded_goal"))?;
    assert!(cursors.len() >= 5);
    assert!(
        cursors
            .windows(2)
            .all(|w| w[0].journal_seq < w[1].journal_seq)
    );
    assert_eq!(
        cursors[0].checkpoint_ref.as_deref(),
        Some("refs/legion/checkpoints/cp-plan-0")
    );
    Ok(())
}

#[tokio::test]
async fn repair_limit_reached_is_sticky_across_pause_resume_and_cursor_rewind() -> TestResult {
    let (store, journal) = open_store_and_journal()?;
    let agents = Arc::new(ScriptedGoalAgentDriver::default());
    let opts = GoalLoopOptions {
        goal_prompt: "Fix impossible sensor".to_owned(),
        planner_prompt: None,
        evaluator_prompt: None,
        skip_planner: true,
        max_repairs: 2,
        max_turns: 10,
        computational_sensors: vec![ComputationalSensorSpec {
            sensor_id: "tsgo".to_owned(),
            label: None,
            argv: Vec::new(),
            tool_hint: Some("tsc".to_owned()),
        }],
        human_gate_categories: Vec::new(),
        touched_paths: Vec::new(),
        checkpoint_ref: None,
        output_schema: None,
        evaluator_schema: None,
        pause_on_repair_limit: true,
        model: None,
        project: None,
        environment: None,
        launch: None,
        timeout_ms: None,
    };
    let def = WorkflowDefinition {
        name: "goal.sticky_limit".to_owned(),
        version: 1,
        payload_schema: Map::new(),
        returns_schema: None,
        resume_after_ms: Vec::new(),
        triggers: Vec::new(),
        has_on_end: false,
        driver: Arc::new(NativeGoalDriver {
            opts,
            fail_until_attempt: 99,
        }),
    };
    let engine = WorkflowEngine::new(
        store,
        vec![def],
        agents.clone(),
        Arc::new(UnavailableForgeDriver),
        true,
    )?;
    let run_id = engine
        .start("goal.sticky_limit", json!({}), "g-lim-1", None, None)
        .await?;

    assert_eq!(agents.starts.load(Ordering::SeqCst), 3);
    let paused = engine.get(&run_id)?;
    assert_eq!(paused.run.status, WorkflowRunStatus::Paused);
    assert!(
        paused
            .run
            .detail
            .as_deref()
            .unwrap_or("")
            .contains(GOAL_STATUS_REPAIR_LIMIT_REACHED)
    );

    engine.resume(&run_id).await?;
    assert_eq!(agents.starts.load(Ordering::SeqCst), 3);
    assert_eq!(engine.get(&run_id)?.run.status, WorkflowRunStatus::Paused);

    let cursors = list_goal_loop_cursors(&journal, &run_id, Some("bounded_goal"))?;
    let first_seq = cursors.first().map_or(1, |c| c.journal_seq);
    let _ = rewind_goal_loop_to_cursor(&journal, &run_id, first_seq, true)?;
    engine.resume(&run_id).await?;
    assert_eq!(agents.starts.load(Ordering::SeqCst), 3);
    Ok(())
}
