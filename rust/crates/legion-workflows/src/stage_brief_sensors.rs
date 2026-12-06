#![forbid(unsafe_code)]
//! Structured computational sensor diagnostic extraction and actionable `"Do instead:"` prompt rendering.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::stage_brief_sensor_parsers::{
    regexes, split_do_instead, try_parse_ah_guard, try_parse_cargo_block, try_parse_oxlint_block,
    try_parse_oxlint_inline, try_parse_tsc, try_parse_vitest_block,
};

/// Maximum structured diagnostics emitted per sensor failure to prevent context bloat.
pub const MAX_DIAGNOSTICS_PER_SENSOR: usize = 12;

/// Computational sensor tool family producing a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorToolKind {
    /// TypeScript / `@effect/tsgo` typechecker (`tsc` / `tsgo`).
    Tsc,
    /// `oxlint` / `oxlint-plugin-legioncode` linter.
    Oxlint,
    /// Rust `cargo check` / `rustc` / `clippy`.
    Cargo,
    /// `vitest` / `vp test` runner.
    Vitest,
    /// `aegis-harness` (`ah guard`) `PreToolUse` policy guard.
    AegisGuard,
    /// Generic argv verification sensor.
    Generic,
}

impl SensorToolKind {
    /// Canonical lowercase tool tag rendered in sensor fix prompts.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tsc => "tsc",
            Self::Oxlint => "oxlint",
            Self::Cargo => "cargo",
            Self::Vitest => "vitest",
            Self::AegisGuard => "ah-guard",
            Self::Generic => "sensor",
        }
    }
}

/// Structured computational sensor diagnostic with exact location, rule ID, and fix guidance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorDiagnostic {
    /// Originating computational sensor family.
    pub tool: SensorToolKind,
    /// Workspace-relative file path when reported by the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// 1-based line number when reported by the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// 1-based column number when reported by the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// Rule or compiler code identifier (e.g. `TS2322`, `legioncode/no-polling-loop-in-tests`, `E0308`).
    pub rule_id: String,
    /// Concise single-line failure summary.
    pub summary: String,
    /// Explicit actionable `"Do instead:"` instruction for the coding agent.
    pub do_instead: String,
}

impl SensorDiagnostic {
    /// Formats `file:line` (or `(workspace)` when no file path applies).
    #[must_use]
    pub fn location_label(&self) -> String {
        match (&self.file, self.line) {
            (Some(f), Some(l)) => format!("{f}:{l}"),
            (Some(f), None) => f.clone(),
            (None, _) => "(workspace)".to_owned(),
        }
    }
}

/// Raw failure log captured from a computational sensor run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorFailureLog {
    /// Stable sensor identifier (e.g. `"typecheck"`, `"oxlint"`, `"ah-guard"`).
    pub sensor_id: String,
    /// Optional explicit tool hint (`"tsc"`, `"oxlint"`, `"cargo"`, `"vitest"`, `"ah"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_hint: Option<String>,
    /// Raw stdout/stderr captured from the sensor invocation.
    pub raw_output: String,
}

/// Extracts bounded, structured [`SensorDiagnostic`] entries from raw computational sensor output.
#[must_use]
pub fn extract_sensor_diagnostics(sensor_id: &str, raw_output: &str) -> Vec<SensorDiagnostic> {
    let re = regexes();
    let lines: Vec<&str> = raw_output.lines().collect();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < lines.len() && out.len() < MAX_DIAGNOSTICS_PER_SENSOR {
        let line = lines[i].trim_end();
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        if let Some(diag) = try_parse_tsc(re, line)
            .or_else(|| try_parse_ah_guard(re, sensor_id, line))
            .or_else(|| try_parse_oxlint_inline(re, line))
        {
            out.push(diag);
            i += 1;
            continue;
        }
        if let Some((diag, consumed)) = try_parse_oxlint_block(re, &lines[i..])
            .or_else(|| try_parse_cargo_block(re, &lines[i..]))
            .or_else(|| try_parse_vitest_block(re, &lines[i..]))
        {
            out.push(diag);
            i += consumed.max(1);
            continue;
        }
        i += 1;
    }

    if out.is_empty() && !raw_output.trim().is_empty() {
        let tool = infer_tool_kind(sensor_id, raw_output);
        let first_meaningful = lines
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .unwrap_or("sensor check failed");
        let (summary, inline_do) = split_do_instead(first_meaningful);
        let rule_id = format!("{}/check-failed", tool.as_str());
        let do_instead =
            inline_do.unwrap_or_else(|| synthesize_do_instead(tool, &rule_id, None, &summary));
        out.push(SensorDiagnostic {
            tool,
            file: None,
            line: None,
            column: None,
            rule_id,
            summary: cap_chars(&summary, 200),
            do_instead,
        });
    }
    out
}

/// Renders structured diagnostics as markdown with `file:line`, `ruleId`, and `"Do instead:"` guidance.
#[must_use]
pub fn format_sensor_diagnostics_markdown(diagnostics: &[SensorDiagnostic]) -> String {
    if diagnostics.is_empty() {
        return String::new();
    }
    let mut md = String::new();
    for diag in diagnostics {
        let _ = writeln!(
            md,
            "- **[{}] `{}` (`{}`)**: {}",
            diag.tool.as_str(),
            diag.location_label(),
            diag.rule_id,
            diag.summary
        );
        let _ = writeln!(md, "  - **Do instead:** {}", diag.do_instead);
    }
    md
}

/// Convenience helper parsing `raw_output` and rendering actionable markdown fix instructions.
#[must_use]
pub fn format_sensor_fix_prompt(sensor_id: &str, raw_output: &str) -> String {
    let diags = extract_sensor_diagnostics(sensor_id, raw_output);
    format_sensor_diagnostics_markdown(&diags)
}

fn infer_tool_kind(sensor_id: &str, raw: &str) -> SensorToolKind {
    let s = sensor_id.to_ascii_lowercase();
    if s.contains("tsc") || s.contains("tsgo") || s.contains("typecheck") {
        SensorToolKind::Tsc
    } else if s.contains("oxlint") || s.contains("lint") {
        SensorToolKind::Oxlint
    } else if s.contains("cargo") || s.contains("clippy") || s.contains("rust") {
        SensorToolKind::Cargo
    } else if s.contains("vitest") || s.contains("test") {
        SensorToolKind::Vitest
    } else if s.contains("ah") || s.contains("aegis") || raw.contains("[ah guard]") {
        SensorToolKind::AegisGuard
    } else {
        SensorToolKind::Generic
    }
}

pub(crate) fn synthesize_do_instead(
    tool: SensorToolKind,
    rule_id: &str,
    file: Option<&str>,
    summary: &str,
) -> String {
    let target = file.unwrap_or("the target file");
    match tool {
        SensorToolKind::Tsc => {
            if rule_id == "TS6133" || summary.contains("never read") {
                format!("Remove the unused declaration in `{target}` or prefix intentionally unused parameters with `_`.")
            } else {
                format!("Read the exact contract/schema definition referenced at `{target}` and align the value or Effect Schema type without introducing `as any` or `@ts-ignore`.")
            }
        }
        SensorToolKind::Oxlint => {
            if rule_id.contains("harness") {
                "Keep `.harness/` files read-only; propose policy or rule changes via `legion_workbench_propose_lesson` for operator approval.".to_owned()
            } else if rule_id.contains("wait") || rule_id.contains("polling") || rule_id.contains("wall-clock") {
                format!("Use deterministic `TestClock.adjust`, `Deferred`, or `OrchestrationEffectWorkerV2.drain` in `{target}` instead of sleeps, polling loops, or wall-clock timestamps.")
            } else {
                format!("Fix the code in `{target}` to satisfy `{rule_id}` directly; never add inline lint-disable comments or loosen lint config.")
            }
        }
        SensorToolKind::Cargo => {
            if rule_id.contains("unwrap_used") {
                format!("Propagate errors with `?` or handle `None`/`Err` explicitly in `{target}` instead of calling `.unwrap()`.")
            } else {
                format!("Inspect `{target}` around the compiler diagnostic `{rule_id}` and fix types, borrows, or trait bounds cleanly without `#[allow(...)]`.")
            }
        }
        SensorToolKind::Vitest => format!(
            "Re-run `vp test run {target}` to reproduce, inspect the failing expectation, and fix the underlying implementation without skipping or weakening the test."
        ),
        SensorToolKind::AegisGuard => {
            "Respect the PreToolUse boundary: do not touch `.harness/`, pass `--no-verify`, or run destructive commands; use sanctioned workspace tools or escalate via human gate.".to_owned()
        }
        SensorToolKind::Generic => format!(
            "Inspect `{target}` for `{rule_id}` and resolve the root cause before re-running the verification check."
        ),
    }
}

pub(crate) fn cap_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    s.push('…');
    s
}
