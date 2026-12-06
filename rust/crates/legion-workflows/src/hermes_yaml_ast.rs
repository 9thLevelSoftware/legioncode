#![forbid(unsafe_code)]
//! Intermediate representation and top-level lowering for `hermes-workflows` YAML definitions.

use std::collections::HashSet;

use legion_contracts::workbench::{HermesYamlNodeSummary, HumanGateCategory};
use serde_json::{Map, Value};

use crate::hermes_yaml_nodes::parse_single_node;
use crate::hermes_yaml_template::validate_templates_in_value;
use crate::hermes_yaml_validate::{
    detect_cycles, opt_str, parse_edges, parse_triggers, resolve_entry_node, validate_node_targets,
};
use crate::stage_goal_loop::ComputationalSensorSpec;
use crate::triggers_hooks::{TriggerDef, format_trigger_summary};

#[derive(Debug, Clone)]
pub(crate) struct HermesSwitchCase {
    pub when: String,
    pub to: String,
}

#[derive(Debug, Clone)]
pub(crate) enum HermesNodeOp {
    Pass {
        output: Value,
    },
    Switch {
        cases: Vec<HermesSwitchCase>,
        default_to: Option<String>,
    },
    AgentTask {
        prompt: String,
        result_contract: Option<Map<String, Value>>,
        goal_mode: bool,
        goal_max_turns: Option<u64>,
        max_repairs: u32,
        computational_sensors: Vec<ComputationalSensorSpec>,
        evaluator_prompt: Option<String>,
        human_gate_categories: Vec<HumanGateCategory>,
        touched_paths: Vec<String>,
        project: Option<String>,
    },
    Wait {
        channel: Option<String>,
        ask_title: Option<String>,
        choices: Vec<String>,
        sleep_ms: Option<i64>,
        timeout_ms: Option<i64>,
    },
    Parallel {
        branches: Vec<String>,
    },
    Join {
        sources: Vec<String>,
    },
    SendMessage {
        channel: String,
        workflow: Option<String>,
        payload: Value,
    },
    Fail {
        reason: String,
    },
    Subworkflow {
        workflow: String,
        version: Option<i64>,
        payload: Value,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct HermesNodeIr {
    pub id: String,
    pub op: HermesNodeOp,
}

#[derive(Debug, Clone)]
pub(crate) struct HermesEdgeIr {
    pub from: String,
    pub to: String,
    pub when: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct HermesWorkflowIr {
    pub workflow_name: String,
    pub version: u64,
    pub payload_schema: Map<String, Value>,
    pub returns_schema: Option<Map<String, Value>>,
    pub triggers: Vec<TriggerDef>,
    pub trigger_summaries: Vec<String>,
    pub entry_node: String,
    pub nodes: Vec<HermesNodeIr>,
    pub edges: Vec<HermesEdgeIr>,
    pub node_summaries: Vec<HermesYamlNodeSummary>,
    pub goal_mode_nodes: Vec<String>,
    pub warnings: Vec<String>,
}

pub(crate) fn lower_hermes_yaml(doc: &Value) -> Result<HermesWorkflowIr, String> {
    let root = doc
        .as_object()
        .ok_or_else(|| "Expected YAML workflow root to be a mapping object.".to_owned())?;
    let mut warnings = Vec::new();
    let workflow_name = resolve_workflow_name(root)?;
    let version = resolve_version(root, &mut warnings)?;
    let payload_schema = root
        .get("payload_schema")
        .or_else(|| root.get("input_schema"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let returns_schema = root
        .get("returns_schema")
        .or_else(|| root.get("output_schema"))
        .and_then(Value::as_object)
        .cloned();

    let triggers = parse_triggers(root.get("triggers"), &workflow_name, &mut warnings)?;
    let trigger_summaries = triggers.iter().map(format_trigger_summary).collect();

    let (nodes, inline_edges, node_summaries, goal_mode_nodes, raw_configs) =
        parse_nodes(root.get("nodes"), &mut warnings)?;
    if nodes.is_empty() {
        return Err(format!("Workflow `{workflow_name}` defines zero `nodes`."));
    }

    let known_ids: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    for (nid, cfg) in &raw_configs {
        validate_templates_in_value(cfg, &known_ids, &format!("nodes.{nid}"))?;
    }

    let mut edges = inline_edges;
    parse_edges(root.get("edges"), &known_ids, &mut edges)?;
    validate_node_targets(&nodes, &known_ids)?;
    let entry_node = resolve_entry_node(root, &nodes, &edges, &known_ids)?;
    detect_cycles(&nodes, &edges)?;

    Ok(HermesWorkflowIr {
        workflow_name,
        version,
        payload_schema,
        returns_schema,
        triggers,
        trigger_summaries,
        entry_node,
        nodes,
        edges,
        node_summaries,
        goal_mode_nodes,
        warnings,
    })
}

fn resolve_workflow_name(root: &Map<String, Value>) -> Result<String, String> {
    let id_str = root
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let name_str = root
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (name_str, id_str) {
        (Some(n), _) if !n.chars().any(char::is_whitespace) => Ok(n.to_owned()),
        (_, Some(id)) if !id.chars().any(char::is_whitespace) => Ok(id.to_owned()),
        (Some(n), _) => Ok(n.replace(char::is_whitespace, "-").to_ascii_lowercase()),
        (None, Some(id)) => Ok(id.replace(char::is_whitespace, "-").to_ascii_lowercase()),
        (None, None) => Err("YAML workflow must define a non-empty `id` or `name`.".to_owned()),
    }
}

fn resolve_version(root: &Map<String, Value>, warnings: &mut Vec<String>) -> Result<u64, String> {
    let Some(v) = root.get("version") else {
        warnings.push("`version` omitted in YAML; defaulted to `1`.".to_owned());
        return Ok(1);
    };
    let parsed = match v {
        Value::Number(n) => n.as_u64().filter(|&x| x >= 1),
        Value::String(s) => s
            .trim()
            .trim_start_matches('v')
            .parse::<u64>()
            .ok()
            .filter(|&x| x >= 1),
        _ => None,
    };
    parsed.ok_or_else(|| "YAML workflow `version` must be a positive integer >= 1.".to_owned())
}

type ParsedNodesTuple = (
    Vec<HermesNodeIr>,
    Vec<HermesEdgeIr>,
    Vec<HermesYamlNodeSummary>,
    Vec<String>,
    Vec<(String, Value)>,
);

fn parse_nodes(
    raw: Option<&Value>,
    warnings: &mut Vec<String>,
) -> Result<ParsedNodesTuple, String> {
    let Some(val) = raw else {
        return Err("YAML workflow is missing required `nodes` section.".to_owned());
    };
    let entries: Vec<(String, Map<String, Value>)> = match val {
        Value::Array(arr) => arr
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let obj = item
                    .as_object()
                    .ok_or_else(|| format!("`nodes[{idx}]` must be a mapping object."))?;
                let id = obj
                    .get("id")
                    .or_else(|| obj.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| format!("`nodes[{idx}]` requires a non-empty `id`."))?;
                Ok((id.to_owned(), obj.clone()))
            })
            .collect::<Result<Vec<_>, String>>()?,
        Value::Object(map) => map
            .iter()
            .map(|(id, item)| {
                let obj = item
                    .as_object()
                    .ok_or_else(|| format!("`nodes.{id}` must be a mapping object."))?;
                Ok((id.trim().to_owned(), obj.clone()))
            })
            .collect::<Result<Vec<_>, String>>()?,
        _ => return Err("`nodes` must be a YAML sequence or mapping.".to_owned()),
    };

    let mut seen = HashSet::new();
    let mut nodes = Vec::with_capacity(entries.len());
    let mut inline_edges = Vec::new();
    let mut summaries = Vec::with_capacity(entries.len());
    let mut goal_nodes = Vec::new();
    let mut raw_configs = Vec::with_capacity(entries.len());

    for (id, obj) in entries {
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate node id `{id}` in YAML workflow."));
        }
        if let Some(next_to) = opt_str(obj.get("next")) {
            inline_edges.push(HermesEdgeIr {
                from: id.clone(),
                to: next_to,
                when: None,
            });
        }
        let (summary_kind, goal_mode, goal_max_turns, op) = parse_single_node(&id, &obj, warnings)?;
        if goal_mode {
            goal_nodes.push(id.clone());
        }
        summaries.push(HermesYamlNodeSummary {
            node_id: id.clone(),
            kind: summary_kind,
            goal_mode,
            goal_max_turns,
        });
        raw_configs.push((id.clone(), Value::Object(obj)));
        nodes.push(HermesNodeIr { id, op });
    }
    Ok((nodes, inline_edges, summaries, goal_nodes, raw_configs))
}
