#![forbid(unsafe_code)]
//! Read-only `.harness/{policy.json,metrics.jsonl,memory/bugs/BUG-*.yaml,hook_tests/}` parsers.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use legion_contracts::workbench::{HarnessRuleOverride, HarnessRuleVerdict};
use serde_json::Value;

use crate::aegis_bridge::{AegisBugMemory, AegisRuleMetric};
use crate::workflow_board_fs::is_symlink_or_reparse_point;

const MAX_METRICS_BYTES: usize = 2 * 1024 * 1024;
const MAX_BUG_FILE_BYTES: usize = 128 * 1024;

pub(crate) fn is_regular_non_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !is_symlink_or_reparse_point(&meta) && meta.is_file())
}

pub(crate) fn read_policy_overrides_file(policy_path: &Path) -> Vec<HarnessRuleOverride> {
    let Ok(raw) = fs::read_to_string(policy_path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    if let Some(arr) = val.get("overrides").and_then(Value::as_array)
        && let Ok(parsed) =
            serde_json::from_value::<Vec<HarnessRuleOverride>>(Value::Array(arr.clone()))
    {
        return parsed;
    }
    let mut out = Vec::new();
    if let Some(rules_obj) = val.get("rules").and_then(Value::as_object) {
        for (rule_id, entry) in rules_obj {
            let trimmed_id = rule_id.trim();
            if trimmed_id.is_empty() {
                continue;
            }
            if let Some(v_str) = entry.as_str()
                && let Some(verdict) = parse_verdict_str(v_str)
            {
                out.push(HarnessRuleOverride {
                    rule_id: trimmed_id.to_owned(),
                    verdict,
                    pattern: None,
                    reason: None,
                });
            } else if let Some(obj) = entry.as_object()
                && let Some(v_str) = obj.get("verdict").and_then(Value::as_str)
                && let Some(verdict) = parse_verdict_str(v_str)
            {
                out.push(HarnessRuleOverride {
                    rule_id: trimmed_id.to_owned(),
                    verdict,
                    pattern: obj
                        .get("pattern")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    reason: obj.get("reason").and_then(Value::as_str).map(str::to_owned),
                });
            }
        }
    }
    out
}

fn parse_verdict_str(raw: &str) -> Option<HarnessRuleVerdict> {
    match raw.trim() {
        "allow" => Some(HarnessRuleVerdict::Allow),
        "ask" => Some(HarnessRuleVerdict::Ask),
        "deny" => Some(HarnessRuleVerdict::Deny),
        "off" => Some(HarnessRuleVerdict::Off),
        _ => None,
    }
}

pub(crate) fn read_metrics_jsonl(metrics_path: &Path) -> (u64, u64, Vec<AegisRuleMetric>) {
    if !is_regular_non_symlink(metrics_path) {
        return (0, 0, Vec::new());
    }
    let Ok(bytes) = fs::read(metrics_path) else {
        return (0, 0, Vec::new());
    };
    let slice = if bytes.len() > MAX_METRICS_BYTES {
        &bytes[bytes.len() - MAX_METRICS_BYTES..]
    } else {
        &bytes[..]
    };
    let text = String::from_utf8_lossy(slice);
    let mut denied = 0_u64;
    let mut asked = 0_u64;
    let mut by_rule: BTreeMap<String, AegisRuleMetric> = BTreeMap::new();

    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let verdict = val
            .get("verdict")
            .or_else(|| val.get("decision"))
            .or_else(|| val.get("action"))
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match verdict.as_str() {
            "deny" | "denied" | "block" => denied += 1,
            "ask" | "asked" | "escalate" => asked += 1,
            _ => continue,
        }
        let rule_id = val
            .get("ruleId")
            .or_else(|| val.get("rule_id"))
            .or_else(|| val.get("rule"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown-rule")
            .to_owned();
        let inc_id = val
            .get("incidentId")
            .or_else(|| val.get("id"))
            .and_then(Value::as_str)
            .map_or_else(|| format!("metrics-line-{}", idx + 1), str::to_owned);
        let target = val
            .get("command")
            .or_else(|| val.get("path"))
            .or_else(|| val.get("target"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let reason = val
            .get("reason")
            .or_else(|| val.get("message"))
            .and_then(Value::as_str)
            .map(str::to_owned);

        let entry = by_rule
            .entry(rule_id.clone())
            .or_insert_with(|| AegisRuleMetric {
                rule_id,
                verdict: if verdict.starts_with("ask") {
                    "ask".to_owned()
                } else {
                    "deny".to_owned()
                },
                count: 0,
                sample_target: target,
                sample_reason: reason,
                incident_refs: Vec::new(),
            });
        entry.count += 1;
        if entry.incident_refs.len() < 8 {
            entry.incident_refs.push(inc_id);
        }
    }

    (denied, asked, by_rule.into_values().collect())
}

pub(crate) fn read_bug_memories(bugs_dir: &Path) -> Vec<AegisBugMemory> {
    let Ok(meta) = fs::symlink_metadata(bugs_dir) else {
        return Vec::new();
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(bugs_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let ext_ok = Path::new(&name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
        if !name.starts_with("BUG-") || !ext_ok || !is_regular_non_symlink(&path) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if bytes.len() > MAX_BUG_FILE_BYTES {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        out.push(parse_bug_yaml(&name, &content));
    }
    out.sort_by(|a, b| a.bug_id.cmp(&b.bug_id));
    out
}

fn parse_bug_yaml(filename: &str, content: &str) -> AegisBugMemory {
    let stem = filename
        .trim_end_matches(".yaml")
        .trim_end_matches(".yml")
        .to_owned();
    let mut map = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches(['"', '\'']).to_owned();
            if !val.is_empty() {
                map.insert(key, val);
            }
        }
    }
    let bug_id = map.remove("id").unwrap_or(stem);
    let title = map
        .remove("title")
        .unwrap_or_else(|| format!("Recorded harness bug {bug_id}"));
    let summary = map
        .remove("summary")
        .or_else(|| map.remove("description"))
        .unwrap_or_else(|| title.clone());
    let occurrences = map
        .get("occurrences")
        .or_else(|| map.get("count"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(2)
        .max(1);
    AegisBugMemory {
        bug_id,
        relative_path: format!(".harness/memory/bugs/{filename}"),
        title,
        summary,
        rule_id: map.remove("rule_id").or_else(|| map.remove("rule")),
        do_instead: map.remove("do_instead").or_else(|| map.remove("fix")),
        occurrences,
    }
}

pub(crate) fn count_hook_test_fixtures(hook_dir: &Path) -> (u64, u64) {
    let Ok(meta) = fs::symlink_metadata(hook_dir) else {
        return (0, 0);
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
        return (0, 0);
    }
    let Ok(entries) = fs::read_dir(hook_dir) else {
        return (0, 0);
    };
    let mut total = 0_u64;
    let mut valid = 0_u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_json = Path::new(&name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        if !is_json || !is_regular_non_symlink(&path) {
            continue;
        }
        total += 1;
        if fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .is_some()
        {
            valid += 1;
        }
    }
    (total, valid)
}
