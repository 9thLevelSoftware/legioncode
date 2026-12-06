#![forbid(unsafe_code)]
//! Flow collection, scalar literal, key/value splitting, and comment stripping helpers for YAML parsing.

use serde_json::{Map, Value};

use crate::hermes_yaml_parser::YamlParseError;

pub(crate) fn parse_scalar_or_flow(raw: &str, line_no: usize) -> Result<Value, YamlParseError> {
    let s = raw.trim();
    if s.starts_with('[') {
        if !s.ends_with(']') {
            return Err(YamlParseError {
                line: line_no,
                message: "Unclosed flow sequence `[`.".to_owned(),
            });
        }
        let inner = s[1..s.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Array(Vec::new()));
        }
        let parts = split_top_level(inner, ',', line_no)?;
        let mut arr = Vec::with_capacity(parts.len());
        for p in parts {
            arr.push(parse_scalar_or_flow(p, line_no)?);
        }
        return Ok(Value::Array(arr));
    }
    if s.starts_with('{') && !s.starts_with("${") {
        if !s.ends_with('}') {
            return Err(YamlParseError {
                line: line_no,
                message: "Unclosed flow mapping `{`.".to_owned(),
            });
        }
        let inner = s[1..s.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let parts = split_top_level(inner, ',', line_no)?;
        let mut obj = Map::new();
        for p in parts {
            let Some((k, v)) = split_key_value(p.trim()) else {
                return Err(YamlParseError {
                    line: line_no,
                    message: format!("Invalid flow mapping entry `{}`.", p.trim()),
                });
            };
            obj.insert(unquote_key(k), parse_scalar_or_flow(v, line_no)?);
        }
        return Ok(Value::Object(obj));
    }
    parse_scalar(s, line_no)
}

fn parse_scalar(s: &str, line_no: usize) -> Result<Value, YamlParseError> {
    if s.starts_with('"') {
        if s.len() < 2 || !s.ends_with('"') {
            return Err(YamlParseError {
                line: line_no,
                message: "Unterminated double-quoted string.".to_owned(),
            });
        }
        return serde_json::from_str::<String>(s)
            .map(Value::String)
            .map_err(|e| YamlParseError {
                line: line_no,
                message: format!("Invalid double-quoted string escape: {e}"),
            });
    }
    if s.starts_with('\'') {
        if s.len() < 2 || !s.ends_with('\'') {
            return Err(YamlParseError {
                line: line_no,
                message: "Unterminated single-quoted string.".to_owned(),
            });
        }
        return Ok(Value::String(s[1..s.len() - 1].replace("''", "'")));
    }
    match s {
        "null" | "Null" | "NULL" | "~" => return Ok(Value::Null),
        "true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if let Ok(i) = s.parse::<i64>() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(f) = s.parse::<f64>()
        && let Some(num) = serde_json::Number::from_f64(f)
    {
        return Ok(Value::Number(num));
    }
    Ok(Value::String(s.to_owned()))
}

pub(crate) fn is_seq_item(content: &str) -> bool {
    content == "-" || content.starts_with("- ")
}

pub(crate) fn strip_seq_marker(content: &str) -> Option<&str> {
    if content == "-" {
        Some("")
    } else {
        content.strip_prefix("- ")
    }
}

pub(crate) fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if b == b'"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if in_single || in_double {
            continue;
        }
        match b {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => {
                let next_ok = bytes.get(idx + 1).is_none_or(u8::is_ascii_whitespace);
                if next_ok && idx > 0 {
                    return Some((line[..idx].trim(), line[idx + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level(input: &str, delim: char, line_no: usize) -> Result<Vec<&str>, YamlParseError> {
    let mut out = Vec::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if in_single || in_double {
            continue;
        }
        match ch {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            c if c == delim && depth == 0 => {
                out.push(input[start..idx].trim());
                start = idx + c.len_utf8();
            }
            _ => {}
        }
    }
    if in_single || in_double || depth != 0 {
        return Err(YamlParseError {
            line: line_no,
            message: "Unbalanced quotes or brackets in flow expression.".to_owned(),
        });
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    Ok(out)
}

pub(crate) fn unquote_key(raw: &str) -> String {
    let s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s[1..s.len() - 1].to_owned()
    } else {
        s.to_owned()
    }
}

pub(crate) fn strip_line_comment(raw: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let bytes = raw.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if b == b'"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if !in_single && !in_double && b == b'#' {
            let prev_ws = idx == 0 || bytes[idx - 1].is_ascii_whitespace();
            if prev_ws {
                return &raw[..idx];
            }
        }
    }
    raw
}
