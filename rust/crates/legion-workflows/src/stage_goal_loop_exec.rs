#![forbid(unsafe_code)]
//! Replay-safe execution state machine for bounded `Planner -> Generator -> Evaluator` goal loops.

use legion_contracts::workbench::HumanGateCategory;
use serde_json::Value;

use crate::engine_replay::ReplayContext;
use crate::engine_step::PassControl;
use crate::stage_brief_sensors::SensorDiagnostic;
use crate::stage_goal_loop::{
    GOAL_STATUS_COMPLETED, GOAL_STATUS_MAX_TURNS_REACHED, GOAL_STATUS_REPAIR_LIMIT_REACHED,
    GoalLoopOptions, GoalLoopOutcome, GoalSensorRunner, SensorEvalResult,
};
use crate::stage_goal_loop_gates::{
    check_and_ask_human_gates, collect_sensor_feedback, record_failure_or_halt,
};
use crate::stage_goal_loop_helpers::{
    build_generator_prompt, finalize_outcome, interpret_evaluator_verdict, load_cursors,
    merge_phase_metadata, parse_json_if_object_str, pause_sticky_limit, push_unique_str,
    read_completed_json, read_repairs_used, record_cursor, run_computational_sensors,
    run_phase_agent,
};

impl ReplayContext {
    /// Executes a bounded `Planner -> Generator -> Evaluator` goal loop with default sensor runner.
    pub async fn goal_loop(
        &mut self,
        name: &str,
        opts: &GoalLoopOptions,
    ) -> Result<GoalLoopOutcome, PassControl> {
        execute_goal_loop(self, name, opts, None).await
    }

    /// Executes a bounded goal loop with an explicit computational sensor runner callback.
    pub async fn goal_loop_with_sensors(
        &mut self,
        name: &str,
        opts: &GoalLoopOptions,
        sensor_runner: Option<&GoalSensorRunner>,
    ) -> Result<GoalLoopOutcome, PassControl> {
        execute_goal_loop(self, name, opts, sensor_runner).await
    }
}

struct LoopRunState {
    limit_key: String,
    terminal_key: String,
    repairs_key: String,
    max_turns: u32,
    turns_used: u32,
    active_checkpoint: Option<String>,
    cumulative_paths: Vec<String>,
    approved_gates: Vec<HumanGateCategory>,
    cursor_seq_idx: u32,
    plan_val: Option<Value>,
    repair_feedback: String,
    last_diagnostics: Vec<SensorDiagnostic>,
    last_output: Value,
}

/// Runs or replays a bounded `Planner -> Generator -> Evaluator` loop against `ctx.journal`.
pub async fn execute_goal_loop(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    sensor_runner: Option<&GoalSensorRunner>,
) -> Result<GoalLoopOutcome, PassControl> {
    ctx.claim(name, false)?;
    let limit_key = format!("goal/{name}/limit_reached");
    let terminal_key = format!("goal/{name}/terminal");
    let repairs_key = format!("goal/{name}/repairs_used");

    if let Some(locked) =
        read_completed_json::<GoalLoopOutcome>(&ctx.journal, &ctx.run_id, &limit_key)?
    {
        if opts.pause_on_repair_limit {
            return pause_sticky_limit(ctx, name, &locked);
        }
        return Ok(locked);
    }
    if let Some(done) =
        read_completed_json::<GoalLoopOutcome>(&ctx.journal, &ctx.run_id, &terminal_key)?
    {
        return Ok(done);
    }

    let mut st = LoopRunState {
        limit_key,
        terminal_key,
        repairs_key,
        max_turns: opts.max_turns.max(1),
        turns_used: 0,
        active_checkpoint: opts.checkpoint_ref.clone(),
        cumulative_paths: opts.touched_paths.clone(),
        approved_gates: Vec::new(),
        cursor_seq_idx: 0,
        plan_val: None,
        repair_feedback: String::new(),
        last_diagnostics: Vec::new(),
        last_output: Value::Null,
    };
    st.plan_val = run_planner_if_enabled(ctx, name, opts, &mut st).await?;

    for attempt in 0..=opts.max_repairs {
        if let Some(outcome) =
            run_single_attempt(ctx, name, opts, attempt, sensor_runner, &mut st).await?
        {
            return Ok(outcome);
        }
    }

    let repairs_used = read_repairs_used(&ctx.journal, &ctx.run_id, &st.repairs_key)?;
    let terminal_key = st.terminal_key.clone();
    finalize_outcome(
        ctx,
        &terminal_key,
        GoalLoopOutcome {
            status: GOAL_STATUS_REPAIR_LIMIT_REACHED.to_owned(),
            plan: st.plan_val,
            output: st.last_output,
            repairs_used,
            max_repairs: opts.max_repairs,
            turns_used: st.turns_used,
            triggered_human_gates: st.approved_gates,
            diagnostics: st.last_diagnostics,
            summary: Some("Repair limit reached.".to_owned()),
            cursors: load_cursors(ctx, name)?,
        },
    )
}

async fn run_planner_if_enabled(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    st: &mut LoopRunState,
) -> Result<Option<Value>, PassControl> {
    if opts.skip_planner {
        return Ok(None);
    }
    let planner_step = format!("{name}/planner");
    let planner_brief = opts.planner_prompt.clone().unwrap_or_else(|| {
        format!(
            "Plan bounded implementation steps and identify touched files for goal:\n{}",
            opts.goal_prompt.trim()
        )
    });
    let raw_plan = run_phase_agent(ctx, &planner_step, &planner_brief, None, opts).await?;
    st.turns_used += 1;
    let parsed = parse_json_if_object_str(raw_plan);
    merge_phase_metadata(&parsed, &mut st.cumulative_paths, &mut st.active_checkpoint);
    record_cursor(
        &ctx.journal,
        &ctx.run_id,
        name,
        "planner",
        st.turns_used,
        0,
        &mut st.cursor_seq_idx,
        st.active_checkpoint.clone(),
    )?;
    Ok(Some(parsed))
}

async fn run_single_attempt(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    attempt: u32,
    sensor_runner: Option<&GoalSensorRunner>,
    st: &mut LoopRunState,
) -> Result<Option<GoalLoopOutcome>, PassControl> {
    if st.turns_used >= st.max_turns {
        return build_max_turns_outcome(ctx, name, opts, st).map(Some);
    }
    let gen_step = format!("{name}/generator/{attempt}");
    let gen_brief =
        build_generator_prompt(opts, st.plan_val.as_ref(), attempt, &st.repair_feedback);
    let raw_gen =
        run_phase_agent(ctx, &gen_step, &gen_brief, opts.output_schema.clone(), opts).await?;
    st.turns_used += 1;
    st.last_output = parse_json_if_object_str(raw_gen);
    merge_phase_metadata(
        &st.last_output,
        &mut st.cumulative_paths,
        &mut st.active_checkpoint,
    );
    record_cursor(
        &ctx.journal,
        &ctx.run_id,
        name,
        "generator",
        st.turns_used,
        attempt,
        &mut st.cursor_seq_idx,
        st.active_checkpoint.clone(),
    )?;

    if let Some(rejected) = check_and_ask_human_gates(
        ctx,
        name,
        opts,
        attempt,
        st.turns_used,
        &st.cumulative_paths,
        &mut st.approved_gates,
        &mut st.cursor_seq_idx,
        st.active_checkpoint.as_deref(),
        st.plan_val.as_ref(),
        &st.last_output,
        &st.repairs_key,
    )? {
        return finalize_outcome(ctx, &st.terminal_key, rejected).map(Some);
    }

    match evaluate_sensors_for_attempt(ctx, name, opts, attempt, sensor_runner, st).await? {
        SensorAttemptStep::Passed => {}
        SensorAttemptStep::RetryRepair => return Ok(None),
        SensorAttemptStep::Halted(halted) => return Ok(Some(*halted)),
    }
    if let Some(eval_out) = run_evaluator_if_configured(ctx, name, opts, attempt, st).await? {
        return Ok(eval_out);
    }

    let repairs_used = read_repairs_used(&ctx.journal, &ctx.run_id, &st.repairs_key)?;
    finalize_outcome(
        ctx,
        &st.terminal_key,
        GoalLoopOutcome {
            status: GOAL_STATUS_COMPLETED.to_owned(),
            plan: st.plan_val.clone(),
            output: st.last_output.clone(),
            repairs_used,
            max_repairs: opts.max_repairs,
            turns_used: st.turns_used,
            triggered_human_gates: st.approved_gates.clone(),
            diagnostics: Vec::new(),
            summary: Some("Goal loop completed all sensors and evaluations.".to_owned()),
            cursors: load_cursors(ctx, name)?,
        },
    )
    .map(Some)
}

enum SensorAttemptStep {
    Passed,
    RetryRepair,
    Halted(Box<GoalLoopOutcome>),
}

async fn evaluate_sensors_for_attempt(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    attempt: u32,
    sensor_runner: Option<&GoalSensorRunner>,
    st: &mut LoopRunState,
) -> Result<SensorAttemptStep, PassControl> {
    let sensor_results =
        run_computational_sensors(ctx, name, attempt, opts, &st.last_output, sensor_runner).await?;
    for sr in &sensor_results {
        for p in &sr.touched_paths {
            push_unique_str(&mut st.cumulative_paths, p);
        }
        if let Some(cp) = &sr.checkpoint_ref {
            st.active_checkpoint = Some(cp.clone());
        }
    }
    if !opts.computational_sensors.is_empty() {
        record_cursor(
            &ctx.journal,
            &ctx.run_id,
            name,
            "sensors",
            st.turns_used,
            attempt,
            &mut st.cursor_seq_idx,
            st.active_checkpoint.clone(),
        )?;
    }
    let failed_sensors: Vec<&SensorEvalResult> =
        sensor_results.iter().filter(|r| !r.passed).collect();
    if failed_sensors.is_empty() {
        st.last_diagnostics.clear();
        return Ok(SensorAttemptStep::Passed);
    }
    let (diags, prompt_buf) = collect_sensor_feedback(opts, &failed_sensors);
    st.last_diagnostics = diags;
    let summary = format!(
        "{} computational sensor(s) failed on attempt {}.",
        failed_sensors.len(),
        attempt + 1
    );
    if let Some(halted) = record_failure_or_halt(
        ctx,
        name,
        opts,
        attempt,
        st.turns_used,
        &st.repairs_key,
        &st.limit_key,
        &st.terminal_key,
        st.plan_val.as_ref(),
        &st.last_output,
        &st.approved_gates,
        &st.last_diagnostics,
        &summary,
    )? {
        return Ok(SensorAttemptStep::Halted(Box::new(halted)));
    }
    st.repair_feedback = prompt_buf;
    Ok(SensorAttemptStep::RetryRepair)
}

async fn run_evaluator_if_configured(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    attempt: u32,
    st: &mut LoopRunState,
) -> Result<Option<Option<GoalLoopOutcome>>, PassControl> {
    let Some(eval_prompt) = &opts.evaluator_prompt else {
        return Ok(None);
    };
    if st.turns_used >= st.max_turns {
        return build_max_turns_outcome(ctx, name, opts, st).map(|o| Some(Some(o)));
    }
    let eval_step = format!("{name}/evaluator/{attempt}");
    let full_eval_brief = format!(
        "{}\n\nCandidate output:\n{}",
        eval_prompt.trim(),
        serde_json::to_string_pretty(&st.last_output).unwrap_or_default()
    );
    let raw_eval = run_phase_agent(
        ctx,
        &eval_step,
        &full_eval_brief,
        opts.evaluator_schema.clone(),
        opts,
    )
    .await?;
    st.turns_used += 1;
    let eval_val = parse_json_if_object_str(raw_eval);
    merge_phase_metadata(
        &eval_val,
        &mut st.cumulative_paths,
        &mut st.active_checkpoint,
    );
    record_cursor(
        &ctx.journal,
        &ctx.run_id,
        name,
        "evaluator",
        st.turns_used,
        attempt,
        &mut st.cursor_seq_idx,
        st.active_checkpoint.clone(),
    )?;
    let (eval_passed, eval_summary, eval_findings) = interpret_evaluator_verdict(&eval_val);
    if eval_passed {
        return Ok(None);
    }
    if let Some(halted) = record_failure_or_halt(
        ctx,
        name,
        opts,
        attempt,
        st.turns_used,
        &st.repairs_key,
        &st.limit_key,
        &st.terminal_key,
        st.plan_val.as_ref(),
        &st.last_output,
        &st.approved_gates,
        &[],
        &eval_summary,
    )? {
        return Ok(Some(Some(halted)));
    }
    st.repair_feedback = format!(
        "### Evaluator Findings\n- {}\n{}",
        eval_summary,
        eval_findings
            .iter()
            .map(|f| format!("- **Do instead:** {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(Some(None))
}

fn build_max_turns_outcome(
    ctx: &ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    st: &LoopRunState,
) -> Result<GoalLoopOutcome, PassControl> {
    let repairs_used = read_repairs_used(&ctx.journal, &ctx.run_id, &st.repairs_key)?;
    finalize_outcome(
        ctx,
        &st.terminal_key,
        GoalLoopOutcome {
            status: GOAL_STATUS_MAX_TURNS_REACHED.to_owned(),
            plan: st.plan_val.clone(),
            output: st.last_output.clone(),
            repairs_used,
            max_repairs: opts.max_repairs,
            turns_used: st.turns_used,
            triggered_human_gates: st.approved_gates.clone(),
            diagnostics: st.last_diagnostics.clone(),
            summary: Some(format!("Goal loop reached maxTurns ({}).", st.max_turns)),
            cursors: load_cursors(ctx, name)?,
        },
    )
}
