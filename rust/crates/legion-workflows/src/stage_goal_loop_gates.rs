#![forbid(unsafe_code)]
//! Sticky repair budget enforcement and blast-radius human gate suspension for `stage_goal_loop`.

use std::fmt::Write as _;

use legion_contracts::workbench::HumanGateCategory;
use serde_json::{Value, json};

use crate::engine_replay::ReplayContext;
use crate::engine_step::PassControl;
use crate::stage_brief_sensors::{
    SensorDiagnostic, extract_sensor_diagnostics, format_sensor_diagnostics_markdown,
};
use crate::stage_goal_loop::{
    GOAL_STATUS_HUMAN_GATE_REJECTED, GOAL_STATUS_REPAIR_LIMIT_REACHED, GoalLoopOptions,
    GoalLoopOutcome, SensorEvalResult, detect_human_gate_categories,
};
use crate::stage_goal_loop_helpers::{
    load_cursors, pause_sticky_limit, persist_completed_json, read_completed_json,
    read_repairs_used, record_cursor, record_sticky_repair_increment,
};

pub(crate) fn collect_sensor_feedback(
    opts: &GoalLoopOptions,
    failed_sensors: &[&SensorEvalResult],
) -> (Vec<SensorDiagnostic>, String) {
    let mut diags = Vec::new();
    let mut prompt_buf = String::new();
    for fs in failed_sensors {
        let hint = opts
            .computational_sensors
            .iter()
            .find(|s| s.sensor_id == fs.sensor_id)
            .and_then(|s| s.tool_hint.as_deref())
            .unwrap_or(fs.sensor_id.as_str());
        let extracted = extract_sensor_diagnostics(hint, &fs.raw_output);
        let _ = writeln!(prompt_buf, "### Sensor `{}` failed", fs.sensor_id);
        prompt_buf.push_str(&format_sensor_diagnostics_markdown(&extracted));
        diags.extend(extracted);
    }
    (diags, prompt_buf)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper bundles sticky journal keys and loop state cleanly"
)]
pub(crate) fn record_failure_or_halt(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    attempt: u32,
    turns_used: u32,
    repairs_key: &str,
    limit_key: &str,
    terminal_key: &str,
    plan_val: Option<&Value>,
    last_output: &Value,
    approved_gates: &[HumanGateCategory],
    diagnostics: &[SensorDiagnostic],
    summary: &str,
) -> Result<Option<GoalLoopOutcome>, PassControl> {
    let used = read_repairs_used(&ctx.journal, &ctx.run_id, repairs_key)?;
    let counted_key = format!("goal/{name}/repair_counted/{attempt}");
    let already_counted =
        read_completed_json::<Value>(&ctx.journal, &ctx.run_id, &counted_key)?.is_some();

    if !already_counted {
        if used >= opts.max_repairs {
            let outcome = GoalLoopOutcome {
                status: GOAL_STATUS_REPAIR_LIMIT_REACHED.to_owned(),
                plan: plan_val.cloned(),
                output: last_output.clone(),
                repairs_used: used,
                max_repairs: opts.max_repairs,
                turns_used,
                triggered_human_gates: approved_gates.to_vec(),
                diagnostics: diagnostics.to_vec(),
                summary: Some(format!(
                    "{GOAL_STATUS_REPAIR_LIMIT_REACHED}: {summary} (repairsUsed={used}/{})",
                    opts.max_repairs
                )),
                cursors: load_cursors(ctx, name)?,
            };
            persist_completed_json(&ctx.journal, &ctx.run_id, limit_key, &outcome)?;
            persist_completed_json(&ctx.journal, &ctx.run_id, terminal_key, &outcome)?;
            if opts.pause_on_repair_limit {
                return pause_sticky_limit(ctx, name, &outcome).map(Some);
            }
            return Ok(Some(outcome));
        }
        record_sticky_repair_increment(
            &ctx.journal,
            &ctx.run_id,
            repairs_key,
            &counted_key,
            used + 1,
        )?;
    }
    Ok(None)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper checks blast-radius categories and suspends via durable ask"
)]
pub(crate) fn check_and_ask_human_gates(
    ctx: &mut ReplayContext,
    name: &str,
    opts: &GoalLoopOptions,
    attempt: u32,
    turns_used: u32,
    cumulative_paths: &[String],
    approved_gates: &mut Vec<HumanGateCategory>,
    cursor_seq_idx: &mut u32,
    active_checkpoint: Option<&str>,
    plan_val: Option<&Value>,
    last_output: &Value,
    repairs_key: &str,
) -> Result<Option<GoalLoopOutcome>, PassControl> {
    let detected = detect_human_gate_categories(cumulative_paths, &opts.human_gate_categories);
    let pending: Vec<HumanGateCategory> = detected
        .into_iter()
        .filter(|c| !approved_gates.contains(c))
        .collect();
    if pending.is_empty() {
        return Ok(None);
    }
    let ask_step = format!("{name}/human_gate/{attempt}");
    let labels: Vec<String> = pending
        .iter()
        .map(|g| {
            serde_json::to_value(g)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default()
        })
        .collect();
    let title = format!(
        "Human gate required ({}) for goal '{name}'",
        labels.join(", ")
    );
    let choices = vec!["approve".to_owned(), "reject".to_owned()];
    let gate_data = json!({
        "goal": name,
        "categories": pending,
        "touchedPaths": cumulative_paths,
        "checkpointRef": active_checkpoint,
    });
    let answer = ctx.ask(
        &ask_step,
        &title,
        &choices,
        Some(&gate_data),
        opts.timeout_ms,
    )?;
    record_cursor(
        &ctx.journal,
        &ctx.run_id,
        name,
        "human_gate",
        turns_used,
        attempt,
        cursor_seq_idx,
        active_checkpoint.map(str::to_owned),
    )?;
    let approved = answer
        .as_ref()
        .and_then(|v| v.get("choice"))
        .and_then(Value::as_str)
        == Some("approve");
    if approved {
        for cat in pending {
            if !approved_gates.contains(&cat) {
                approved_gates.push(cat);
            }
        }
        Ok(None)
    } else {
        let repairs_used = read_repairs_used(&ctx.journal, &ctx.run_id, repairs_key)?;
        Ok(Some(GoalLoopOutcome {
            status: GOAL_STATUS_HUMAN_GATE_REJECTED.to_owned(),
            plan: plan_val.cloned(),
            output: last_output.clone(),
            repairs_used,
            max_repairs: opts.max_repairs,
            turns_used,
            triggered_human_gates: pending,
            diagnostics: Vec::new(),
            summary: Some(format!(
                "Operator rejected human gate ({}).",
                labels.join(", ")
            )),
            cursors: load_cursors(ctx, name)?,
        }))
    }
}
