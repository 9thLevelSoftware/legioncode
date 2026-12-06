#![forbid(unsafe_code)]
//! Replay-safe DAG execution driver for compiled `hermes-workflows` YAML definitions.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::engine::WorkflowBodyDriver;
use crate::engine_agent::AgentStepOptions;
use crate::engine_replay::ReplayContext;
use crate::engine_step::{ChildOutcome, PassControl, PassOutcome, StepRetry};
use crate::hermes_yaml_ast::{HermesNodeIr, HermesNodeOp, HermesWorkflowIr};
use crate::hermes_yaml_template::{
    evaluate_condition, evaluate_template_str, evaluate_template_value,
};
use crate::stage_goal_loop::{DEFAULT_GOAL_MAX_TURNS, GoalLoopOptions};
use crate::traits::BoxFuture;
use crate::types::SignalAddress;

pub(crate) struct HermesYamlDriver {
    pub ir: Arc<HermesWorkflowIr>,
}

impl WorkflowBodyDriver for HermesYamlDriver {
    fn run_pass<'a>(&'a self, ctx: &'a mut ReplayContext) -> BoxFuture<'a, PassOutcome> {
        Box::pin(async move { execute_hermes_dag(ctx, &self.ir).await })
    }
}

async fn execute_hermes_dag(ctx: &mut ReplayContext, ir: &HermesWorkflowIr) -> PassOutcome {
    let node_map: HashMap<&str, &HermesNodeIr> =
        ir.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut outputs: Map<String, Value> = Map::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    queue.push_back(ir.entry_node.clone());
    let mut last_val = Value::Null;

    while let Some(node_id) = queue.pop_front() {
        if visited.contains(&node_id) {
            continue;
        }
        let Some(&node) = node_map.get(node_id.as_str()) else {
            return PassOutcome::Faulted(format!("Unknown DAG node `{node_id}`."));
        };
        if let HermesNodeOp::Join { sources } = &node.op
            && !sources.is_empty()
            && !queue.is_empty()
            && !sources.iter().all(|s| outputs.contains_key(s))
        {
            continue;
        }
        visited.insert(node_id.clone());

        let scope = build_template_scope(&ctx.input, &outputs, &ctx.run_id);
        match execute_single_node(ctx, node, &scope, &outputs).await {
            Ok(NodeStepAction::Continue {
                value,
                explicit_next,
                include_outgoing_edges,
            }) => {
                last_val = value.clone();
                outputs.insert(node_id.clone(), value);
                let updated_scope = build_template_scope(&ctx.input, &outputs, &ctx.run_id);
                if let Some(targets) = explicit_next {
                    for t in targets {
                        queue.push_back(t);
                    }
                }
                if include_outgoing_edges {
                    for edge in ir.edges.iter().filter(|e| e.from == node_id) {
                        let cond_ok = edge
                            .when
                            .as_deref()
                            .is_none_or(|w| evaluate_condition(w, &updated_scope));
                        if cond_ok {
                            queue.push_back(edge.to.clone());
                        }
                    }
                }
            }
            Ok(NodeStepAction::Fail { reason }) => {
                return PassOutcome::Stopped {
                    skipped: false,
                    reason,
                };
            }
            Err(PassControl::Suspend) => return PassOutcome::Suspended,
            Err(PassControl::Stop { skipped, reason }) => {
                return PassOutcome::Stopped { skipped, reason };
            }
            Err(PassControl::Fault(err)) => return PassOutcome::Faulted(err),
        }
    }

    PassOutcome::Completed(json!({ "last": last_val, "nodes": outputs }))
}

enum NodeStepAction {
    Continue {
        value: Value,
        explicit_next: Option<Vec<String>>,
        include_outgoing_edges: bool,
    },
    Fail {
        reason: String,
    },
}

impl NodeStepAction {
    const fn cont(value: Value) -> Self {
        Self::Continue {
            value,
            explicit_next: None,
            include_outgoing_edges: true,
        }
    }
}

async fn execute_single_node(
    ctx: &mut ReplayContext,
    node: &HermesNodeIr,
    scope: &Value,
    outputs: &Map<String, Value>,
) -> Result<NodeStepAction, PassControl> {
    match &node.op {
        HermesNodeOp::Pass { output } => {
            let evaluated = evaluate_template_value(output, scope);
            let val = ctx
                .step(&node.id, None, StepRetry::default(), |_| {
                    let v = evaluated.clone();
                    Box::pin(async move { Ok(v) })
                })
                .await?;
            Ok(NodeStepAction::cont(val))
        }
        HermesNodeOp::Switch { cases, default_to } => {
            let chosen = cases
                .iter()
                .find(|c| evaluate_condition(&c.when, scope))
                .map(|c| c.to.clone())
                .or_else(|| default_to.clone());
            let next = chosen.clone().map_or_else(Vec::new, |t| vec![t]);
            let val = ctx
                .step(&node.id, None, StepRetry::default(), |_| {
                    let t = chosen.clone();
                    Box::pin(async move { Ok(json!({ "selected": t })) })
                })
                .await?;
            Ok(NodeStepAction::Continue {
                value: val,
                explicit_next: Some(next),
                include_outgoing_edges: false,
            })
        }
        HermesNodeOp::AgentTask { .. } => exec_agent_task_node(ctx, node, scope).await,
        HermesNodeOp::Wait {
            channel,
            ask_title,
            choices,
            sleep_ms,
            timeout_ms,
        } => exec_wait_node(
            ctx,
            &node.id,
            channel.as_deref(),
            ask_title.as_deref(),
            choices,
            *sleep_ms,
            *timeout_ms,
        ),
        HermesNodeOp::Parallel { branches } => {
            let val = ctx
                .step(&node.id, None, StepRetry::default(), |_| {
                    let b = branches.clone();
                    Box::pin(async move { Ok(json!({ "branches": b })) })
                })
                .await?;
            Ok(NodeStepAction::Continue {
                value: val,
                explicit_next: Some(branches.clone()),
                include_outgoing_edges: true,
            })
        }
        HermesNodeOp::Join { sources } => exec_join_node(ctx, &node.id, sources, outputs).await,
        HermesNodeOp::SendMessage {
            channel,
            workflow,
            payload,
        } => {
            exec_send_message_node(ctx, &node.id, channel, workflow.as_deref(), payload, scope)
                .await
        }
        HermesNodeOp::Fail { reason } => {
            let rendered = match evaluate_template_str(reason, scope) {
                Value::String(s) => s,
                other => other.to_string(),
            };
            Ok(NodeStepAction::Fail { reason: rendered })
        }
        HermesNodeOp::Subworkflow {
            workflow,
            version,
            payload,
        } => exec_subworkflow_node(ctx, &node.id, workflow, *version, payload, scope).await,
    }
}

async fn exec_subworkflow_node(
    ctx: &mut ReplayContext,
    node_id: &str,
    workflow: &str,
    version: Option<i64>,
    payload: &Value,
    scope: &Value,
) -> Result<NodeStepAction, PassControl> {
    let child_payload = evaluate_template_value(payload, scope);
    let outcome = ctx
        .invoke(node_id, workflow, version, child_payload, None)
        .await?;
    let val = match outcome {
        ChildOutcome::Completed { value } => value,
        other => serde_json::to_value(other).map_err(|e| PassControl::Fault(e.to_string()))?,
    };
    Ok(NodeStepAction::cont(val))
}

async fn exec_agent_task_node(
    ctx: &mut ReplayContext,
    node: &HermesNodeIr,
    scope: &Value,
) -> Result<NodeStepAction, PassControl> {
    let HermesNodeOp::AgentTask {
        prompt,
        result_contract,
        goal_mode,
        goal_max_turns,
        max_repairs,
        computational_sensors,
        evaluator_prompt,
        human_gate_categories,
        touched_paths,
        project,
    } = &node.op
    else {
        return Err(PassControl::Fault("expected AgentTask op".to_owned()));
    };
    let rendered_prompt = match evaluate_template_str(prompt, scope) {
        Value::String(s) => s,
        other => other.to_string(),
    };
    if *goal_mode {
        let goal_opts = GoalLoopOptions {
            goal_prompt: rendered_prompt,
            planner_prompt: None,
            evaluator_prompt: evaluator_prompt.clone(),
            skip_planner: false,
            max_repairs: *max_repairs,
            max_turns: goal_max_turns
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(DEFAULT_GOAL_MAX_TURNS),
            computational_sensors: computational_sensors.clone(),
            human_gate_categories: human_gate_categories.clone(),
            touched_paths: touched_paths.clone(),
            checkpoint_ref: None,
            output_schema: result_contract.clone(),
            evaluator_schema: None,
            pause_on_repair_limit: false,
            model: None,
            project: project.clone(),
            environment: None,
            launch: None,
            timeout_ms: None,
        };
        let outcome = ctx.goal_loop(&node.id, &goal_opts).await?;
        let val = serde_json::to_value(outcome).map_err(|e| PassControl::Fault(e.to_string()))?;
        return Ok(NodeStepAction::cont(val));
    }
    let opts = AgentStepOptions {
        brief: rendered_prompt,
        title: Some(node.id.clone()),
        returns_schema: result_contract.clone(),
        model: None,
        project: project.clone(),
        environment: None,
        thread: None,
        issue: None,
        launch: None,
        timeout_ms: None,
        quiet_ms: None,
    };
    let (val, _thr) = ctx.agent(&node.id, &opts).await?;
    Ok(NodeStepAction::cont(val))
}

fn exec_wait_node(
    ctx: &mut ReplayContext,
    node_id: &str,
    channel: Option<&str>,
    ask_title: Option<&str>,
    choices: &[String],
    sleep_ms: Option<i64>,
    timeout_ms: Option<i64>,
) -> Result<NodeStepAction, PassControl> {
    if let Some(ms) = sleep_ms {
        ctx.sleep(node_id, ms)?;
        return Ok(NodeStepAction::cont(json!({ "sleptMs": ms })));
    }
    if !choices.is_empty() || ask_title.is_some() {
        let title = ask_title.unwrap_or(node_id);
        let opts_choices = if choices.is_empty() {
            vec!["approve".to_owned(), "reject".to_owned()]
        } else {
            choices.to_vec()
        };
        let ans = ctx.ask(node_id, title, &opts_choices, None, timeout_ms)?;
        return Ok(NodeStepAction::cont(ans.unwrap_or(Value::Null)));
    }
    let waited = ctx.wait(node_id, &Map::new(), channel, timeout_ms, None)?;
    Ok(NodeStepAction::cont(waited.unwrap_or(Value::Null)))
}

async fn exec_join_node(
    ctx: &mut ReplayContext,
    node_id: &str,
    sources: &[String],
    outputs: &Map<String, Value>,
) -> Result<NodeStepAction, PassControl> {
    let mut aggregated = Map::new();
    if sources.is_empty() {
        for (k, v) in outputs {
            aggregated.insert(k.clone(), v.clone());
        }
    } else {
        for s in sources {
            if let Some(v) = outputs.get(s) {
                aggregated.insert(s.clone(), v.clone());
            }
        }
    }
    let val = ctx
        .step(node_id, None, StepRetry::default(), |_| {
            let agg = Value::Object(aggregated.clone());
            Box::pin(async move { Ok(agg) })
        })
        .await?;
    Ok(NodeStepAction::cont(val))
}

async fn exec_send_message_node(
    ctx: &mut ReplayContext,
    node_id: &str,
    channel: &str,
    workflow: Option<&str>,
    payload: &Value,
    scope: &Value,
) -> Result<NodeStepAction, PassControl> {
    let msg_val = evaluate_template_value(payload, scope);
    let ch = channel.to_owned();
    let wf = workflow.map_or_else(|| ctx.workflow.clone(), str::to_owned);
    let val = ctx
        .step(node_id, None, StepRetry::default(), |sctx| {
            let c = ch.clone();
            let w = wf.clone();
            let m = msg_val.clone();
            Box::pin(async move {
                let delivery = sctx
                    .signal(
                        SignalAddress::Channel {
                            workflow: w,
                            channel: c.clone(),
                        },
                        m.clone(),
                        None,
                        None,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "channel": c, "delivery": delivery, "payload": m }))
            })
        })
        .await?;
    Ok(NodeStepAction::cont(val))
}

fn build_template_scope(input: &Value, outputs: &Map<String, Value>, run_id: &str) -> Value {
    json!({
        "input": input,
        "payload": input,
        "nodes": Value::Object(outputs.clone()),
        "steps": Value::Object(outputs.clone()),
        "run": { "id": run_id },
    })
}
