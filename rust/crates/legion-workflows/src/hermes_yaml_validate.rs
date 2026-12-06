#![forbid(unsafe_code)]
//! Trigger decoding, DAG edge/target validation, and cycle detection for `hermes-workflows` YAML.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::hermes_yaml_ast::{HermesEdgeIr, HermesNodeIr, HermesNodeOp};
use crate::hermes_yaml_template::validate_template_str;
use crate::triggers_hooks::{
    TriggerDef, check_triggers, daily_trigger, every_trigger, issues_opened_trigger,
    pull_requests_opened_trigger,
};

pub(crate) fn parse_triggers(
    raw: Option<&Value>,
    workflow_name: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<TriggerDef>, String> {
    let Some(val) = raw else {
        return Ok(Vec::new());
    };
    let items: Vec<Value> = match val {
        Value::Array(arr) => arr.clone(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let mut m = v.as_object().cloned().unwrap_or_default();
                m.entry("type".to_owned())
                    .or_insert_with(|| Value::String(k.clone()));
                Value::Object(m)
            })
            .collect(),
        _ => return Err("`triggers` must be a YAML sequence or mapping.".to_owned()),
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let kind = obj
            .get("type")
            .or_else(|| obj.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some(every_val) = obj
            .get("every")
            .or_else(|| obj.get("every_ms"))
            .or_else(|| {
                (kind == "every" || kind == "interval")
                    .then(|| obj.get("interval"))
                    .flatten()
            })
        {
            out.push(every_trigger(parse_duration_ms(every_val)?)?);
        } else if let Some(daily_val) = obj
            .get("daily")
            .or_else(|| obj.get("time_of_day"))
            .or_else(|| (kind == "daily").then(|| obj.get("at")).flatten())
        {
            let tod = daily_val
                .as_str()
                .ok_or_else(|| "`daily` trigger requires `HH:MM` string.".to_owned())?;
            let weekdays = obj.get("weekdays").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(|d| d.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect::<Vec<u8>>()
            });
            out.push(daily_trigger(tod, weekdays)?);
        } else if kind == "webhook" || obj.contains_key("webhook") {
            let name = obj
                .get("name")
                .or_else(|| obj.get("webhook"))
                .and_then(Value::as_str)
                .unwrap_or("default")
                .trim()
                .to_owned();
            out.push(TriggerDef::Webhook { name, key_fn: None });
        } else if kind == "issues_opened" {
            let project = obj
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_owned();
            out.push(issues_opened_trigger(
                project,
                str_vec(obj.get("labels")),
                opt_str(obj.get("query")),
            ));
        } else if kind == "pull_requests_opened" {
            let project = obj
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_owned();
            out.push(pull_requests_opened_trigger(
                project,
                opt_str(obj.get("query")),
            ));
        } else {
            warnings.push(format!(
                "Skipped unsupported trigger entry in `{workflow_name}`: {item}"
            ));
        }
    }
    check_triggers(workflow_name, &out)?;
    Ok(out)
}

pub(crate) fn parse_edges(
    raw: Option<&Value>,
    known_ids: &HashSet<String>,
    edges: &mut Vec<HermesEdgeIr>,
) -> Result<(), String> {
    if let Some(val) = raw {
        let arr = val
            .as_array()
            .ok_or_else(|| "`edges` must be a YAML sequence.".to_owned())?;
        for (idx, item) in arr.iter().enumerate() {
            let obj = item
                .as_object()
                .ok_or_else(|| format!("`edges[{idx}]` must be a mapping object."))?;
            let from = opt_str(obj.get("from").or_else(|| obj.get("source")))
                .ok_or_else(|| format!("`edges[{idx}]` missing `from`."))?;
            let to = opt_str(obj.get("to").or_else(|| obj.get("target")))
                .ok_or_else(|| format!("`edges[{idx}]` missing `to`."))?;
            let when = opt_str(obj.get("when").or_else(|| obj.get("condition")));
            if let Some(ref cond) = when {
                let wrapped = if cond.contains("${") {
                    cond.clone()
                } else {
                    format!("${{ {cond} }}")
                };
                validate_template_str(&wrapped, known_ids, &format!("edges[{idx}].when"))?;
            }
            edges.push(HermesEdgeIr { from, to, when });
        }
    }
    for edge in edges {
        if !known_ids.contains(&edge.from) {
            return Err(format!(
                "Edge `from` references unknown node `{}`.",
                edge.from
            ));
        }
        if !known_ids.contains(&edge.to) {
            return Err(format!("Edge `to` references unknown node `{}`.", edge.to));
        }
    }
    Ok(())
}

pub(crate) fn validate_node_targets(
    nodes: &[HermesNodeIr],
    known_ids: &HashSet<String>,
) -> Result<(), String> {
    for node in nodes {
        match &node.op {
            HermesNodeOp::Switch { cases, default_to } => {
                for c in cases {
                    if !known_ids.contains(&c.to) {
                        return Err(format!(
                            "Switch `{}` targets unknown node `{}`.",
                            node.id, c.to
                        ));
                    }
                }
                if let Some(def) = default_to
                    && !known_ids.contains(def)
                {
                    return Err(format!(
                        "Switch `{}` default targets unknown node `{def}`.",
                        node.id
                    ));
                }
            }
            HermesNodeOp::Parallel { branches } => {
                for b in branches {
                    if !known_ids.contains(b) {
                        return Err(format!(
                            "Parallel `{}` branch references unknown node `{b}`.",
                            node.id
                        ));
                    }
                }
            }
            HermesNodeOp::Join { sources } => {
                for s in sources {
                    if !known_ids.contains(s) {
                        return Err(format!(
                            "Join `{}` source references unknown node `{s}`.",
                            node.id
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn resolve_entry_node(
    root: &Map<String, Value>,
    nodes: &[HermesNodeIr],
    edges: &[HermesEdgeIr],
    known_ids: &HashSet<String>,
) -> Result<String, String> {
    if let Some(explicit) = opt_str(root.get("entry").or_else(|| root.get("start"))) {
        if !known_ids.contains(&explicit) {
            return Err(format!("`entry` references unknown node `{explicit}`."));
        }
        return Ok(explicit);
    }
    let mut incoming: HashSet<&str> = edges.iter().map(|e| e.to.as_str()).collect();
    for n in nodes {
        if let HermesNodeOp::Switch { cases, default_to } = &n.op {
            for c in cases {
                incoming.insert(c.to.as_str());
            }
            if let Some(d) = default_to {
                incoming.insert(d.as_str());
            }
        } else if let HermesNodeOp::Parallel { branches } = &n.op {
            for b in branches {
                incoming.insert(b.as_str());
            }
        }
    }
    nodes
        .iter()
        .find(|n| !incoming.contains(n.id.as_str()))
        .or_else(|| nodes.first())
        .map(|n| n.id.clone())
        .ok_or_else(|| "Unable to determine workflow entry node.".to_owned())
}

pub(crate) fn detect_cycles(nodes: &[HermesNodeIr], edges: &[HermesEdgeIr]) -> Result<(), String> {
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges {
        adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
    }
    for n in nodes {
        match &n.op {
            HermesNodeOp::Switch { cases, default_to } => {
                let list = adj.entry(n.id.as_str()).or_default();
                for c in cases {
                    list.push(c.to.as_str());
                }
                if let Some(d) = default_to {
                    list.push(d.as_str());
                }
            }
            HermesNodeOp::Parallel { branches } => {
                let list = adj.entry(n.id.as_str()).or_default();
                for b in branches {
                    list.push(b.as_str());
                }
            }
            _ => {}
        }
    }
    let mut color: HashMap<&str, u8> = HashMap::new();
    for n in nodes {
        if color.get(n.id.as_str()).copied().unwrap_or(0) == 0 {
            dfs_cycle(n.id.as_str(), &adj, &mut color)?;
        }
    }
    Ok(())
}

fn dfs_cycle<'a>(
    u: &'a str,
    adj: &HashMap<&'a str, Vec<&'a str>>,
    color: &mut HashMap<&'a str, u8>,
) -> Result<(), String> {
    color.insert(u, 1);
    if let Some(neighbors) = adj.get(u) {
        for &v in neighbors {
            match color.get(v).copied().unwrap_or(0) {
                1 => {
                    return Err(format!(
                        "Cycle detected in YAML workflow graph involving `{u}` -> `{v}` (use `goal_mode: true` on `agent_task` for bounded loops)."
                    ));
                }
                0 => dfs_cycle(v, adj, color)?,
                _ => {}
            }
        }
    }
    color.insert(u, 2);
    Ok(())
}

pub(crate) fn parse_duration_ms(val: &Value) -> Result<i64, String> {
    if let Some(ms) = val.as_i64() {
        return Ok(ms);
    }
    let Some(raw) = val.as_str().map(str::trim) else {
        return Err(format!("Invalid duration `{val}`."));
    };
    if let Ok(ms) = raw.parse::<i64>() {
        return Ok(ms);
    }
    let split = raw.find(|c: char| !c.is_ascii_digit()).unwrap_or(raw.len());
    let num = raw[..split]
        .parse::<i64>()
        .map_err(|_| format!("Invalid duration `{raw}`."))?;
    let unit = raw[split..].trim().to_ascii_lowercase();
    let mult = match unit.as_str() {
        "ms" => 1,
        "s" | "sec" | "secs" => 1_000,
        "m" | "min" | "mins" => 60_000,
        "h" | "hr" | "hrs" => 3_600_000,
        "d" | "day" | "days" => 86_400_000,
        _ => return Err(format!("Unsupported duration unit `{unit}` in `{raw}`.")),
    };
    Ok(num.saturating_mul(mult))
}

pub(crate) fn opt_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) fn str_vec(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
