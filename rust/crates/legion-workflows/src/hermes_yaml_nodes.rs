#![forbid(unsafe_code)]
//! Per-node primitive lowering (`pass`, `switch`, `agent_task`, `wait`, `parallel`, `join`,
//! `send_message`, `fail`, `subworkflow`) for `hermes-workflows` YAML.

use legion_contracts::workbench::{HermesYamlNodeKind, HumanGateCategory};
use serde_json::{Map, Value};

use crate::hermes_yaml_ast::{HermesNodeOp, HermesSwitchCase};
use crate::hermes_yaml_validate::{opt_str, parse_duration_ms, str_vec};
use crate::stage_goal_loop::{ComputationalSensorSpec, DEFAULT_GOAL_MAX_REPAIRS};

type LoweredNode = (HermesYamlNodeKind, bool, Option<u64>, HermesNodeOp);

pub(crate) fn parse_single_node(
    id: &str,
    obj: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> Result<LoweredNode, String> {
    let raw_type = obj
        .get("type")
        .or_else(|| obj.get("kind"))
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| format!("Node `{id}` is missing `type`."))?;
    let goal_mode = obj
        .get("goal_mode")
        .or_else(|| obj.get("goalMode"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let goal_max_turns = obj
        .get("goal_max_turns")
        .or_else(|| obj.get("goalMaxTurns"))
        .and_then(Value::as_u64);
    if goal_max_turns == Some(0) {
        return Err(format!("Node `{id}`: `goal_max_turns` must be >= 1."));
    }

    match raw_type {
        "pass" => Ok((HermesYamlNodeKind::Pass, false, None, parse_pass_op(obj))),
        "switch" => parse_switch_node(id, obj),
        "agent_task" => parse_agent_task_node(id, obj, goal_mode, goal_max_turns),
        "wait" => Ok((HermesYamlNodeKind::Wait, false, None, parse_wait_op(obj))),
        "parallel" => parse_parallel_node(id, obj),
        "join" => Ok((HermesYamlNodeKind::Join, false, None, parse_join_op(obj))),
        "send_message" => Ok(parse_send_message_node(id, obj, warnings)),
        "fail" => Ok((
            HermesYamlNodeKind::Fail,
            false,
            None,
            parse_fail_op(id, obj),
        )),
        "subworkflow" => parse_subworkflow_node(id, obj),
        other => Err(format!(
            "Node `{id}` uses unsupported node type `{other}` (expected `pass`, `switch`, `agent_task`, `wait`, `parallel`, `join`, `send_message`, `fail`, or `subworkflow`)."
        )),
    }
}

fn parse_pass_op(obj: &Map<String, Value>) -> HermesNodeOp {
    HermesNodeOp::Pass {
        output: obj
            .get("output")
            .or_else(|| obj.get("result"))
            .or_else(|| obj.get("value"))
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    }
}

fn parse_wait_op(obj: &Map<String, Value>) -> HermesNodeOp {
    HermesNodeOp::Wait {
        channel: opt_str(obj.get("channel").or_else(|| obj.get("signal"))),
        ask_title: opt_str(
            obj.get("question")
                .or_else(|| obj.get("ask_title"))
                .or_else(|| obj.get("title")),
        ),
        choices: str_vec(obj.get("choices")),
        sleep_ms: obj
            .get("sleep_ms")
            .or_else(|| obj.get("duration"))
            .and_then(|v| parse_duration_ms(v).ok()),
        timeout_ms: obj
            .get("timeout_ms")
            .or_else(|| obj.get("timeout"))
            .and_then(|v| parse_duration_ms(v).ok()),
    }
}

fn parse_parallel_node(id: &str, obj: &Map<String, Value>) -> Result<LoweredNode, String> {
    let branches = str_vec(obj.get("branches").or_else(|| obj.get("targets")));
    if branches.is_empty() {
        return Err(format!(
            "`parallel` node `{id}` must list non-empty `branches`."
        ));
    }
    Ok((
        HermesYamlNodeKind::Parallel,
        false,
        None,
        HermesNodeOp::Parallel { branches },
    ))
}

fn parse_join_op(obj: &Map<String, Value>) -> HermesNodeOp {
    HermesNodeOp::Join {
        sources: str_vec(
            obj.get("sources")
                .or_else(|| obj.get("inputs"))
                .or_else(|| obj.get("branches")),
        ),
    }
}

fn parse_send_message_node(
    id: &str,
    obj: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> LoweredNode {
    warnings.push(format!(
        "Node `{id}` (`send_message`) mapped to signal step and summarized as `pass`."
    ));
    (
        HermesYamlNodeKind::Pass,
        false,
        None,
        HermesNodeOp::SendMessage {
            channel: opt_str(obj.get("channel").or_else(|| obj.get("to")))
                .unwrap_or_else(|| id.to_owned()),
            workflow: opt_str(obj.get("workflow")),
            payload: obj
                .get("payload")
                .or_else(|| obj.get("message"))
                .cloned()
                .unwrap_or(Value::Null),
        },
    )
}

fn parse_fail_op(id: &str, obj: &Map<String, Value>) -> HermesNodeOp {
    HermesNodeOp::Fail {
        reason: opt_str(
            obj.get("reason")
                .or_else(|| obj.get("message"))
                .or_else(|| obj.get("error")),
        )
        .unwrap_or_else(|| format!("Workflow failed at node `{id}`")),
    }
}

fn parse_subworkflow_node(id: &str, obj: &Map<String, Value>) -> Result<LoweredNode, String> {
    let workflow = opt_str(obj.get("workflow").or_else(|| obj.get("target")))
        .ok_or_else(|| format!("`subworkflow` node `{id}` requires `workflow`."))?;
    Ok((
        HermesYamlNodeKind::Subworkflow,
        false,
        None,
        HermesNodeOp::Subworkflow {
            workflow,
            version: obj.get("version").and_then(Value::as_i64),
            payload: obj
                .get("payload")
                .or_else(|| obj.get("input"))
                .cloned()
                .unwrap_or(Value::Null),
        },
    ))
}

fn parse_switch_node(id: &str, obj: &Map<String, Value>) -> Result<LoweredNode, String> {
    let mut cases = Vec::new();
    if let Some(arr) = obj.get("cases").and_then(Value::as_array) {
        for c in arr {
            let Some(co) = c.as_object() else { continue };
            let when = opt_str(co.get("when").or_else(|| co.get("condition")))
                .ok_or_else(|| format!("Switch node `{id}` case missing `when`."))?;
            let to = opt_str(co.get("to").or_else(|| co.get("target")))
                .ok_or_else(|| format!("Switch node `{id}` case missing `to`."))?;
            cases.push(HermesSwitchCase { when, to });
        }
    }
    Ok((
        HermesYamlNodeKind::Switch,
        false,
        None,
        HermesNodeOp::Switch {
            cases,
            default_to: opt_str(obj.get("default").or_else(|| obj.get("otherwise"))),
        },
    ))
}

fn parse_agent_task_node(
    id: &str,
    obj: &Map<String, Value>,
    goal_mode: bool,
    goal_max_turns: Option<u64>,
) -> Result<LoweredNode, String> {
    let prompt = opt_str(
        obj.get("prompt")
            .or_else(|| obj.get("brief"))
            .or_else(|| obj.get("goal")),
    )
    .ok_or_else(|| format!("`agent_task` node `{id}` requires a non-empty `prompt`."))?;
    let result_contract = obj
        .get("result_contract")
        .or_else(|| obj.get("resultContract"))
        .and_then(Value::as_object)
        .cloned();
    let max_repairs = obj
        .get("max_repairs")
        .or_else(|| obj.get("maxRepairs"))
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(DEFAULT_GOAL_MAX_REPAIRS);
    let computational_sensors = obj
        .get("computational_sensors")
        .or_else(|| obj.get("computationalSensors"))
        .map(|v| serde_json::from_value::<Vec<ComputationalSensorSpec>>(v.clone()))
        .transpose()
        .map_err(|e| format!("Node `{id}` invalid `computational_sensors`: {e}"))?
        .unwrap_or_default();
    let human_gate_categories = obj
        .get("human_gate_categories")
        .or_else(|| obj.get("humanGateCategories"))
        .map(|v| serde_json::from_value::<Vec<HumanGateCategory>>(v.clone()))
        .transpose()
        .map_err(|e| format!("Node `{id}` invalid `human_gate_categories`: {e}"))?
        .unwrap_or_default();
    let capped_turns = if goal_mode { goal_max_turns } else { None };
    Ok((
        HermesYamlNodeKind::AgentTask,
        goal_mode,
        capped_turns,
        HermesNodeOp::AgentTask {
            prompt,
            result_contract,
            goal_mode,
            goal_max_turns: capped_turns,
            max_repairs,
            computational_sensors,
            evaluator_prompt: opt_str(
                obj.get("evaluator_prompt")
                    .or_else(|| obj.get("evaluatorPrompt")),
            ),
            human_gate_categories,
            touched_paths: str_vec(obj.get("touched_paths").or_else(|| obj.get("touchedPaths"))),
            project: opt_str(obj.get("project")),
        },
    ))
}
