#![forbid(unsafe_code)]
//! Internal prompt builders, journal persistence, and sensor/evaluator helpers for `stage_goal_loop`.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::engine_agent::AgentStepOptions;
use crate::engine_replay::ReplayContext;
use crate::engine_step::{PassControl, StepRetry};
use crate::journal::{JournalEntryStatus, WorkflowJournal};
use crate::stage_goal_loop::{
    GOAL_STATUS_REPAIR_LIMIT_REACHED, GoalLoopCheckpointCursor, GoalLoopOptions, GoalLoopOutcome,
    GoalSensorRunner, SensorEvalResult, list_goal_loop_cursors,
};

pub(crate) async fn run_computational_sensors(
    ctx: &mut ReplayContext,
    name: &str,
    attempt: u32,
    opts: &GoalLoopOptions,
    gen_output: &Value,
    sensor_runner: Option<&GoalSensorRunner>,
) -> Result<Vec<SensorEvalResult>, PassControl> {
    if opts.computational_sensors.is_empty() {
        return Ok(Vec::new());
    }
    let step_name = format!("{name}/sensors/{attempt}");
    let specs = opts.computational_sensors.clone();
    let gen_clone = gen_output.clone();
    let project_dir = opts.project.clone();

    let val = ctx
        .step(&step_name, None, StepRetry::default(), |_sctx| {
            let specs_in = specs.clone();
            let gen_in = gen_clone.clone();
            let proj = project_dir.clone();
            let runner_futs: Option<Vec<_>> = sensor_runner.map(|runner| {
                specs_in
                    .iter()
                    .map(|spec| runner(spec, attempt, &gen_in))
                    .collect()
            });
            Box::pin(async move {
                if let Some(futs) = runner_futs {
                    let mut results = Vec::with_capacity(futs.len());
                    for fut in futs {
                        results.push(fut.await?);
                    }
                    return serde_json::to_value(results).map_err(|e| e.to_string());
                }
                let mut results = Vec::with_capacity(specs_in.len());
                for spec in &specs_in {
                    if let Some(inline) = find_inline_sensor_result(&gen_in, &spec.sensor_id) {
                        results.push(inline);
                        continue;
                    }
                    if let Some((prog, args)) = spec.argv.split_first()
                        && let Some(ref dir_str) = proj
                        && Path::new(dir_str).is_dir()
                    {
                        let output = tokio::process::Command::new(prog)
                            .args(args)
                            .current_dir(dir_str)
                            .output()
                            .await
                            .map_err(|e| format!("sensor '{}' spawn error: {e}", spec.sensor_id))?;
                        let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
                        if !output.stderr.is_empty() {
                            if !combined.is_empty() {
                                combined.push('\n');
                            }
                            combined.push_str(&String::from_utf8_lossy(&output.stderr));
                        }
                        results.push(SensorEvalResult {
                            sensor_id: spec.sensor_id.clone(),
                            passed: output.status.success(),
                            raw_output: combined,
                            touched_paths: Vec::new(),
                            checkpoint_ref: None,
                        });
                        continue;
                    }
                    results.push(SensorEvalResult {
                        sensor_id: spec.sensor_id.clone(),
                        passed: true,
                        raw_output: String::new(),
                        touched_paths: Vec::new(),
                        checkpoint_ref: None,
                    });
                }
                serde_json::to_value(results).map_err(|e| e.to_string())
            })
        })
        .await?;
    serde_json::from_value(val).map_err(|e| PassControl::Fault(e.to_string()))
}

pub(crate) async fn run_phase_agent(
    ctx: &mut ReplayContext,
    step_name: &str,
    brief: &str,
    returns_schema: Option<Map<String, Value>>,
    opts: &GoalLoopOptions,
) -> Result<Value, PassControl> {
    let agent_opts = AgentStepOptions {
        brief: brief.to_owned(),
        title: Some(step_name.to_owned()),
        returns_schema,
        model: opts.model.clone(),
        project: opts.project.clone(),
        environment: opts.environment.clone(),
        thread: None,
        issue: None,
        launch: opts.launch.clone(),
        timeout_ms: opts.timeout_ms,
        quiet_ms: None,
    };
    let (val, _thread) = ctx.agent(step_name, &agent_opts).await?;
    Ok(val)
}

pub(crate) fn build_generator_prompt(
    opts: &GoalLoopOptions,
    plan: Option<&Value>,
    attempt: u32,
    repair_feedback: &str,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## Goal\n{}\n", opts.goal_prompt.trim());
    if let Some(p) = plan {
        let rendered = match p {
            Value::String(s) => s.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
        if !rendered.trim().is_empty() {
            let _ = writeln!(out, "## Plan\n{}\n", rendered.trim());
        }
    }
    if attempt > 0 && !repair_feedback.trim().is_empty() {
        let _ = writeln!(
            out,
            "## Actionable Repair Instructions (Repair Attempt {attempt}/{})\n{}",
            opts.max_repairs,
            repair_feedback.trim()
        );
    }
    out
}

pub(crate) fn parse_json_if_object_str(val: Value) -> Value {
    if let Value::String(ref s) = val {
        let trimmed = s.trim();
        if trimmed.starts_with('{')
            && trimmed.ends_with('}')
            && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
        {
            return parsed;
        }
    }
    val
}

pub(crate) fn merge_phase_metadata(
    val: &Value,
    cumulative_paths: &mut Vec<String>,
    active_checkpoint: &mut Option<String>,
) {
    if let Some(arr) = val.get("touchedPaths").and_then(Value::as_array) {
        for item in arr.iter().filter_map(Value::as_str) {
            push_unique_str(cumulative_paths, item);
        }
    }
    if let Some(cp) = val
        .get("checkpointRef")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        *active_checkpoint = Some(cp.to_owned());
    }
}

fn find_inline_sensor_result(gen_val: &Value, sensor_id: &str) -> Option<SensorEvalResult> {
    let arr = gen_val.get("sensorResults")?.as_array()?;
    for item in arr {
        if item.get("sensorId").and_then(Value::as_str) == Some(sensor_id) {
            return serde_json::from_value(item.clone()).ok();
        }
    }
    None
}

pub(crate) fn interpret_evaluator_verdict(val: &Value) -> (bool, String, Vec<String>) {
    if let Some(passed) = val.get("passed").and_then(Value::as_bool) {
        let summary = val
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or(if passed {
                "Evaluator passed."
            } else {
                "Evaluator reported findings."
            })
            .to_owned();
        let findings = val
            .get("findings")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        return (passed, summary, findings);
    }
    if let Value::String(s) = val {
        let lower = s.to_ascii_lowercase();
        let failed = lower.starts_with("fail") || lower.contains("\"passed\":false");
        return (!failed, s.clone(), Vec::new());
    }
    (true, "Evaluator passed.".to_owned(), Vec::new())
}

#[expect(
    clippy::too_many_arguments,
    reason = "cursor recorder captures goal phase, turn, repair, and checkpoint metadata"
)]
pub(crate) fn record_cursor(
    journal: &WorkflowJournal,
    run_id: &str,
    goal_name: &str,
    phase: &str,
    turn_index: u32,
    repair_index: u32,
    cursor_idx: &mut u32,
    checkpoint_ref: Option<String>,
) -> Result<(), PassControl> {
    let idx = *cursor_idx;
    *cursor_idx += 1;
    let entry_key = format!("goal/{goal_name}/cursor/{idx}");
    if read_completed_json::<GoalLoopCheckpointCursor>(journal, run_id, &entry_key)?.is_some() {
        return Ok(());
    }
    let cursor = GoalLoopCheckpointCursor {
        goal_name: goal_name.to_owned(),
        phase: phase.to_owned(),
        turn_index,
        repair_index,
        journal_seq: 0,
        entry_key: entry_key.clone(),
        checkpoint_ref,
    };
    persist_completed_json(journal, run_id, &entry_key, &cursor)
}

pub(crate) fn load_cursors(
    ctx: &ReplayContext,
    goal_name: &str,
) -> Result<Vec<GoalLoopCheckpointCursor>, PassControl> {
    list_goal_loop_cursors(&ctx.journal, &ctx.run_id, Some(goal_name))
        .map_err(|e| PassControl::Fault(e.to_string()))
}

pub(crate) fn finalize_outcome(
    ctx: &ReplayContext,
    terminal_key: &str,
    outcome: GoalLoopOutcome,
) -> Result<GoalLoopOutcome, PassControl> {
    persist_completed_json(&ctx.journal, &ctx.run_id, terminal_key, &outcome)?;
    Ok(outcome)
}

pub(crate) fn pause_sticky_limit(
    ctx: &ReplayContext,
    name: &str,
    outcome: &GoalLoopOutcome,
) -> Result<GoalLoopOutcome, PassControl> {
    let msg = outcome
        .summary
        .clone()
        .unwrap_or_else(|| format!("{name}: {GOAL_STATUS_REPAIR_LIMIT_REACHED}"));
    ctx.store
        .run_paused(&ctx.run_id, &msg, Some(true))
        .map_err(|e| PassControl::Fault(e.to_string()))?;
    Err(PassControl::Suspend)
}

pub(crate) fn read_repairs_used(
    journal: &WorkflowJournal,
    run_id: &str,
    repairs_key: &str,
) -> Result<u32, PassControl> {
    let val = read_completed_json::<Value>(journal, run_id, repairs_key)?;
    Ok(val
        .and_then(|v| v.get("repairsUsed").and_then(Value::as_u64))
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0))
}

pub(crate) fn read_completed_json<T: serde::de::DeserializeOwned>(
    journal: &WorkflowJournal,
    run_id: &str,
    key: &str,
) -> Result<Option<T>, PassControl> {
    let entry = journal
        .get_entry(run_id, key)
        .map_err(|e| PassControl::Fault(e.to_string()))?;
    if let Some(e) = entry
        && e.status == JournalEntryStatus::Completed
        && let Some(raw) = e.payload_json
    {
        let parsed =
            serde_json::from_str::<T>(&raw).map_err(|err| PassControl::Fault(err.to_string()))?;
        return Ok(Some(parsed));
    }
    Ok(None)
}

pub(crate) fn persist_completed_json<T: serde::Serialize>(
    journal: &WorkflowJournal,
    run_id: &str,
    key: &str,
    val: &T,
) -> Result<(), PassControl> {
    let json_val = serde_json::to_value(val).map_err(|e| PassControl::Fault(e.to_string()))?;
    journal
        .record_activity_success(run_id, key, &json_val)
        .map_err(|e| PassControl::Fault(e.to_string()))
}

pub(crate) fn record_sticky_repair_increment(
    journal: &WorkflowJournal,
    run_id: &str,
    repairs_key: &str,
    counted_key: &str,
    next_used: u32,
) -> Result<(), PassControl> {
    persist_completed_json(
        journal,
        run_id,
        repairs_key,
        &json!({ "repairsUsed": next_used }),
    )?;
    persist_completed_json(journal, run_id, counted_key, &Value::Bool(true))
}

pub(crate) fn push_unique_str(vec: &mut Vec<String>, item: &str) {
    let trimmed = item.trim();
    if !trimmed.is_empty() && !vec.iter().any(|existing| existing == trimmed) {
        vec.push(trimmed.to_owned());
    }
}
