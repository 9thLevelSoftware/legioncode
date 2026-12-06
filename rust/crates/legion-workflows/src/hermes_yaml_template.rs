#![forbid(unsafe_code)]
//! `${ ... }` template validation, JSON value interpolation, and switch/edge condition evaluation
//! for `hermes-workflows` YAML definitions.

use std::collections::HashSet;

use serde_json::{Map, Value};

/// Validates all `${ ... }` template expressions inside `val`, rejecting unbalanced braces,
/// unknown root namespaces, or references to undeclared node IDs.
pub(crate) fn validate_templates_in_value(
    val: &Value,
    known_nodes: &HashSet<String>,
    context_label: &str,
) -> Result<(), String> {
    match val {
        Value::String(s) => validate_template_str(s, known_nodes, context_label),
        Value::Array(arr) => {
            for item in arr {
                validate_templates_in_value(item, known_nodes, context_label)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                validate_templates_in_value(v, known_nodes, &format!("{context_label}.{k}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(crate) fn validate_template_str(
    text: &str,
    known_nodes: &HashSet<String>,
    context_label: &str,
) -> Result<(), String> {
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(format!(
                "{context_label}: unclosed `${{ ... }}` template expression in `{text}`."
            ));
        };
        let expr = after[..end].trim();
        if expr.is_empty() {
            return Err(format!(
                "{context_label}: empty `${{ }}` template expression."
            ));
        }
        validate_single_expr(expr, known_nodes, context_label)?;
        rest = &after[end + 1..];
    }
    Ok(())
}

fn validate_single_expr(
    expr: &str,
    known_nodes: &HashSet<String>,
    context_label: &str,
) -> Result<(), String> {
    let mut lhs = expr;
    for op in ["==", "!=", ">=", "<=", ">", "<"] {
        if let Some(idx) = expr.find(op) {
            lhs = &expr[..idx];
            break;
        }
    }
    let lhs = lhs.trim();
    if is_literal_token(lhs) {
        return Ok(());
    }
    let mut segs = lhs.split('.');
    let root = segs.next().unwrap_or("");
    match root {
        "input" | "payload" | "run" | "vars" | "env" => Ok(()),
        "nodes" | "steps" => {
            let Some(node_id) = segs.next().filter(|s| !s.is_empty()) else {
                return Err(format!(
                    "{context_label}: template `${{ {expr} }}` must name a node after `{root}.`."
                ));
            };
            if !known_nodes.contains(node_id) {
                return Err(format!(
                    "{context_label}: template `${{ {expr} }}` references unknown node `{node_id}`."
                ));
            }
            Ok(())
        }
        other => Err(format!(
            "{context_label}: unsupported template root `{other}` in `${{ {expr} }}` (expected `input`, `payload`, `nodes`, `steps`, `vars`, `env`, or `run`)."
        )),
    }
}

/// Evaluates `${ ... }` references recursively against `scope` (`{ input, payload, nodes, steps, run }`).
pub(crate) fn evaluate_template_value(val: &Value, scope: &Value) -> Value {
    match val {
        Value::String(s) => evaluate_template_str(s, scope),
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|item| evaluate_template_value(item, scope))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), evaluate_template_value(v, scope));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Evaluates a string containing zero, one (exact value-preserving), or multiple `${ ... }` interpolations.
pub(crate) fn evaluate_template_str(text: &str, scope: &Value) -> Value {
    let trimmed = text.trim();
    if trimmed.starts_with("${")
        && trimmed.ends_with('}')
        && !trimmed[2..trimmed.len() - 1].contains("${")
    {
        let expr = trimmed[2..trimmed.len() - 1].trim();
        return eval_expr(expr, scope);
    }
    if !text.contains("${") {
        return Value::String(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return Value::String(out);
        };
        let resolved = eval_expr(after[..end].trim(), scope);
        match resolved {
            Value::String(s) => out.push_str(&s),
            Value::Null => {}
            other => out.push_str(&other.to_string()),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Value::String(out)
}

/// Evaluates a boolean switch/edge condition (`${ nodes.x.status == 'ok' }`, `nodes.x.ok == true`, etc.).
pub(crate) fn evaluate_condition(cond_raw: &str, scope: &Value) -> bool {
    let trimmed = cond_raw.trim();
    let unwrapped = if trimmed.starts_with("${") && trimmed.ends_with('}') {
        trimmed[2..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    let val = eval_expr(unwrapped, scope);
    is_truthy(&val)
}

fn eval_expr(expr: &str, scope: &Value) -> Value {
    for op in ["==", "!=", ">=", "<=", ">", "<"] {
        if let Some(idx) = expr.find(op) {
            let left = eval_atom(expr[..idx].trim(), scope);
            let right = eval_atom(expr[idx + op.len()..].trim(), scope);
            let res = compare_values(&left, &right, op);
            return Value::Bool(res);
        }
    }
    eval_atom(expr, scope)
}

fn eval_atom(token: &str, scope: &Value) -> Value {
    let s = token.trim();
    if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        return Value::String(s[1..s.len() - 1].to_owned());
    }
    match s {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        "null" => return Value::Null,
        _ => {}
    }
    if let Ok(i) = s.parse::<i64>() {
        return Value::Number(i.into());
    }
    if let Ok(f) = s.parse::<f64>()
        && let Some(n) = serde_json::Number::from_f64(f)
    {
        return Value::Number(n);
    }
    lookup_path(scope, s)
}

fn lookup_path(scope: &Value, path: &str) -> Value {
    let mut cur = scope;
    let mut segs = path.split('.').peekable();
    let root = segs.peek().copied().unwrap_or("");
    for seg in segs {
        if seg.is_empty() {
            continue;
        }
        match cur {
            Value::Object(map) => {
                if let Some(next) = map.get(seg) {
                    cur = next;
                } else if (root == "nodes" || root == "steps") && seg == "output" {
                    // Allow `${ nodes.foo.output.bar }` and `${ nodes.foo.bar }` interchangeably.
                } else {
                    return Value::Null;
                }
            }
            Value::Array(arr) => {
                let Ok(idx) = seg.parse::<usize>() else {
                    return Value::Null;
                };
                let Some(next) = arr.get(idx) else {
                    return Value::Null;
                };
                cur = next;
            }
            _ => return Value::Null,
        }
    }
    cur.clone()
}

fn compare_values(left: &Value, right: &Value, op: &str) -> bool {
    match op {
        "==" => left == right,
        "!=" => left != right,
        ">" | ">=" | "<" | "<=" => {
            let Some(l) = left.as_f64() else {
                return false;
            };
            let Some(r) = right.as_f64() else {
                return false;
            };
            match op {
                ">" => l > r,
                ">=" => l >= r,
                "<" => l < r,
                "<=" => l <= r,
                _ => false,
            }
        }
        _ => false,
    }
}

fn is_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty() && s != "false" && s != "0",
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn is_literal_token(s: &str) -> bool {
    matches!(s, "true" | "false" | "null")
        || s.parse::<f64>().is_ok()
        || (s.starts_with('\'') && s.ends_with('\''))
        || (s.starts_with('"') && s.ends_with('"'))
}
