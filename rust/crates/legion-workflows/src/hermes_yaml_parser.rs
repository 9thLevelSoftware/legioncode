#![forbid(unsafe_code)]
//! Zero-dependency YAML 1.2 Core Schema subset parser producing [`serde_json::Value`] with line diagnostics.

use serde_json::{Map, Value};

use crate::hermes_yaml_scalars::{
    is_seq_item, parse_scalar_or_flow, split_key_value, strip_line_comment, strip_seq_marker,
    unquote_key,
};

/// Line-annotated error returned when parsing invalid YAML workflow syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlParseError {
    /// 1-based line number where the syntax error occurred.
    pub line: usize,
    /// Human-readable error explanation.
    pub message: String,
}

#[derive(Debug, Clone)]
struct Line<'a> {
    no: usize,
    indent: usize,
    content: &'a str,
}

/// Parses a YAML document into a [`serde_json::Value`], rejecting tabs and malformed indentation.
pub fn parse_yaml_value(source: &str) -> Result<Value, YamlParseError> {
    let trimmed = source.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str(trimmed).map_err(|e| YamlParseError {
            line: e.line().max(1),
            message: format!("Invalid JSON/flow YAML syntax: {e}"),
        });
    }

    let raw_lines: Vec<&str> = source.lines().collect();
    let mut lines: Vec<Line<'_>> = Vec::new();
    for (idx, &raw) in raw_lines.iter().enumerate() {
        let line_no = idx + 1;
        let indent_part = raw
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect::<String>();
        if indent_part.contains('\t') {
            return Err(YamlParseError {
                line: line_no,
                message: "Tabs are not permitted for YAML indentation; use spaces.".to_owned(),
            });
        }
        let stripped = strip_line_comment(raw).trim_end();
        let content = stripped.trim_start();
        if content.is_empty() || content == "---" || content == "..." {
            continue;
        }
        lines.push(Line {
            no: line_no,
            indent: raw.len() - raw.trim_start_matches(' ').len(),
            content,
        });
    }

    if lines.is_empty() {
        return Ok(Value::Null);
    }
    let mut cursor = 0usize;
    let base_indent = lines[0].indent;
    parse_node(&lines, &raw_lines, &mut cursor, base_indent)
}

fn parse_node(
    lines: &[Line<'_>],
    raw_lines: &[&str],
    cursor: &mut usize,
    min_indent: usize,
) -> Result<Value, YamlParseError> {
    let Some(first) = lines.get(*cursor) else {
        return Ok(Value::Null);
    };
    if first.indent < min_indent {
        return Ok(Value::Null);
    }
    if is_seq_item(first.content) {
        parse_sequence(lines, raw_lines, cursor, first.indent)
    } else if split_key_value(first.content).is_some() {
        parse_mapping_into(lines, raw_lines, cursor, first.indent).map(Value::Object)
    } else {
        let out = parse_scalar_or_flow(first.content, first.no)?;
        *cursor += 1;
        Ok(out)
    }
}

fn parse_sequence(
    lines: &[Line<'_>],
    raw_lines: &[&str],
    cursor: &mut usize,
    seq_indent: usize,
) -> Result<Value, YamlParseError> {
    let mut items = Vec::new();
    while let Some(cur) = lines.get(*cursor) {
        if cur.indent < seq_indent {
            break;
        }
        if cur.indent > seq_indent {
            return Err(YamlParseError {
                line: cur.no,
                message: format!(
                    "Unexpected indentation ({}) inside sequence at indent {seq_indent}.",
                    cur.indent
                ),
            });
        }
        let Some(rest_raw) = strip_seq_marker(cur.content) else {
            break;
        };
        let rest = rest_raw.trim();
        let item_line_no = cur.no;
        if rest.is_empty() {
            *cursor += 1;
            if let Some(next) = lines.get(*cursor)
                && next.indent > seq_indent
            {
                items.push(parse_node(lines, raw_lines, cursor, next.indent)?);
            } else {
                items.push(Value::Null);
            }
            continue;
        }
        if is_seq_item(rest) {
            let inner_indent = cur.indent + (cur.content.len() - rest_raw.trim_start().len());
            let mut sub = vec![Line {
                no: item_line_no,
                indent: inner_indent,
                content: rest,
            }];
            *cursor += 1;
            while let Some(n) = lines.get(*cursor) {
                if n.indent < inner_indent {
                    break;
                }
                sub.push(n.clone());
                *cursor += 1;
            }
            let mut sub_cur = 0usize;
            items.push(parse_sequence(&sub, raw_lines, &mut sub_cur, inner_indent)?);
            continue;
        }
        if let Some((k, v)) = split_key_value(rest) {
            let map_indent = cur.indent + (cur.content.len() - rest_raw.trim_start().len());
            *cursor += 1;
            let mut map = Map::new();
            let first_val =
                parse_entry_value(lines, raw_lines, cursor, map_indent, item_line_no, v)?;
            map.insert(unquote_key(k), first_val);
            if let Some(next) = lines.get(*cursor)
                && next.indent >= map_indent
                && (next.indent > seq_indent || !is_seq_item(next.content))
            {
                let extra = parse_mapping_into(lines, raw_lines, cursor, next.indent)?;
                for (ek, ev) in extra {
                    map.insert(ek, ev);
                }
            }
            items.push(Value::Object(map));
            continue;
        }
        *cursor += 1;
        items.push(parse_scalar_or_flow(rest, item_line_no)?);
    }
    Ok(Value::Array(items))
}

fn parse_mapping_into(
    lines: &[Line<'_>],
    raw_lines: &[&str],
    cursor: &mut usize,
    map_indent: usize,
) -> Result<Map<String, Value>, YamlParseError> {
    let mut map = Map::new();
    while let Some(cur) = lines.get(*cursor) {
        if cur.indent < map_indent {
            break;
        }
        if cur.indent > map_indent {
            return Err(YamlParseError {
                line: cur.no,
                message: format!(
                    "Unexpected indentation ({}) inside mapping at indent {map_indent}.",
                    cur.indent
                ),
            });
        }
        if is_seq_item(cur.content) {
            break;
        }
        let Some((key_raw, val_raw)) = split_key_value(cur.content) else {
            return Err(YamlParseError {
                line: cur.no,
                message: format!(
                    "Expected `key: value` mapping entry, got `{}`.",
                    cur.content
                ),
            });
        };
        let key = unquote_key(key_raw);
        let entry_line = cur.no;
        *cursor += 1;
        let val = parse_entry_value(lines, raw_lines, cursor, map_indent, entry_line, val_raw)?;
        map.insert(key, val);
    }
    Ok(map)
}

fn parse_entry_value(
    lines: &[Line<'_>],
    raw_lines: &[&str],
    cursor: &mut usize,
    parent_indent: usize,
    entry_line: usize,
    val_raw: &str,
) -> Result<Value, YamlParseError> {
    let trimmed = val_raw.trim();
    if matches!(trimmed, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
        let folded = trimmed.starts_with('>');
        let keep_trailing = !trimmed.ends_with('-');
        let text =
            collect_block_scalar(raw_lines, entry_line, parent_indent, folded, keep_trailing);
        while let Some(n) = lines.get(*cursor) {
            if n.indent <= parent_indent {
                break;
            }
            *cursor += 1;
        }
        return Ok(Value::String(text));
    }
    if trimmed.is_empty() {
        if let Some(next) = lines.get(*cursor) {
            if next.indent > parent_indent {
                return parse_node(lines, raw_lines, cursor, next.indent);
            }
            if next.indent == parent_indent && is_seq_item(next.content) {
                return parse_sequence(lines, raw_lines, cursor, parent_indent);
            }
        }
        return Ok(Value::Null);
    }
    parse_scalar_or_flow(trimmed, entry_line)
}

fn collect_block_scalar(
    raw_lines: &[&str],
    header_line_no: usize,
    parent_indent: usize,
    folded: bool,
    keep_trailing: bool,
) -> String {
    let mut collected: Vec<&str> = Vec::new();
    let mut block_indent: Option<usize> = None;
    for &raw in raw_lines.iter().skip(header_line_no) {
        let non_ws = raw.trim_start_matches(' ');
        let ind = raw.len() - non_ws.len();
        if non_ws.trim().is_empty() {
            if block_indent.is_some() {
                collected.push("");
            }
            continue;
        }
        if ind <= parent_indent {
            break;
        }
        let bi = *block_indent.get_or_insert(ind);
        collected.push(&raw[ind.min(bi)..]);
    }
    while collected.last().is_some_and(|l| l.is_empty()) {
        collected.pop();
    }
    let mut out = if folded {
        collected.join(" ")
    } else {
        collected.join("\n")
    };
    if keep_trailing && !out.is_empty() && !folded {
        out.push('\n');
    }
    out
}
