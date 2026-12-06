#![forbid(unsafe_code)]
//! Regex-backed per-tool parsers (`tsc`/`tsgo`, `oxlint`, `cargo`, `vitest`, `ah guard`) for sensor diagnostics.

use std::sync::OnceLock;

use regex::Regex;

use crate::stage_brief_sensors::{
    SensorDiagnostic, SensorToolKind, cap_chars, synthesize_do_instead,
};

pub(crate) struct SensorRegexes {
    pub tsc_paren: Regex,
    pub tsc_colon: Regex,
    pub oxlint_box_loc: Regex,
    pub oxlint_header: Regex,
    pub oxlint_inline: Regex,
    pub cargo_header: Regex,
    pub cargo_arrow: Regex,
    pub cargo_lint: Regex,
    pub vitest_fail: Regex,
    pub vitest_loc: Regex,
    pub ah_rule: Regex,
}

pub(crate) fn regexes() -> &'static SensorRegexes {
    static RE: OnceLock<SensorRegexes> = OnceLock::new();
    RE.get_or_init(|| SensorRegexes {
        tsc_paren: Regex::new(
            r"^\s*(?P<file>[^\s(:][^(:]*?)\((?P<line>\d+),(?P<col>\d+)\):\s*(?:error|warning)\s+(?P<rule>TS\d+|effect\([^)]+\)):\s*(?P<msg>.+)$",
        )
        .unwrap_or_else(|_| unreachable!()),
        tsc_colon: Regex::new(
            r"^\s*(?P<file>[^\s:][^:]*?):(?P<line>\d+):(?P<col>\d+)\s*-\s*(?:error|warning)\s+(?P<rule>TS\d+|effect\([^)]+\)):\s*(?P<msg>.+)$",
        )
        .unwrap_or_else(|_| unreachable!()),
        oxlint_box_loc: Regex::new(r"[╭┌][─-]+\[(?P<file>[^:\]]+):(?P<line>\d+):(?P<col>\d+)\]")
            .unwrap_or_else(|_| unreachable!()),
        oxlint_header: Regex::new(
            r"^\s*[×x!⚠]\s+(?P<rule>[A-Za-z0-9_./-]+(?:\([A-Za-z0-9_./-]+\))?):\s*(?P<msg>.+)$",
        )
        .unwrap_or_else(|_| unreachable!()),
        oxlint_inline: Regex::new(
            r"^\s*(?P<file>[^\s:]+\.(?:tsx?|jsx?|mjs|cjs)):(?P<line>\d+):(?P<col>\d+)\s+(?:error|warning)\s+\[?(?P<rule>[A-Za-z0-9_./-]+(?:\([A-Za-z0-9_./-]+\))?)\]?\s*:?\s*(?P<msg>.+)$",
        )
        .unwrap_or_else(|_| unreachable!()),
        cargo_header: Regex::new(
            r"^\s*(?:error|warning)(?:\[(?P<rule>[A-Za-z0-9_:]+)\])?:\s*(?P<msg>.+)$",
        )
        .unwrap_or_else(|_| unreachable!()),
        cargo_arrow: Regex::new(r"^\s*-->\s*(?P<file>[^:\s]+):(?P<line>\d+):(?P<col>\d+)")
            .unwrap_or_else(|_| unreachable!()),
        cargo_lint: Regex::new(r"#\[(?:warn|deny|forbid)\((?P<lint>[A-Za-z0-9_:]+)\)\]")
            .unwrap_or_else(|_| unreachable!()),
        vitest_fail: Regex::new(
            r"^\s*FAIL\s+(?P<file>[^\s>]+\.(?:test|spec)\.[A-Za-z0-9]+)(?:\s*>\s*(?P<msg>.+))?$",
        )
        .unwrap_or_else(|_| unreachable!()),
        vitest_loc: Regex::new(
            r"(?:❯|at\s+[^\s(]+\s+\()?(?P<file>[^\s():]+\.(?:tsx?|jsx?|mjs)):(?P<line>\d+):(?P<col>\d+)",
        )
        .unwrap_or_else(|_| unreachable!()),
        ah_rule: Regex::new(
            r#"(?i)(?:rule(?:_id|Id)?\s*[=:]\s*[`"']?([A-Za-z0-9_./-]+)[`"']?|\[ah\s+guard[:\s]+([A-Za-z0-9_./-]+)\])"#,
        )
        .unwrap_or_else(|_| unreachable!()),
    })
}

pub(crate) fn try_parse_tsc(re: &SensorRegexes, line: &str) -> Option<SensorDiagnostic> {
    let caps = re
        .tsc_paren
        .captures(line)
        .or_else(|| re.tsc_colon.captures(line))?;
    let file = normalize_rel_path(caps.name("file")?.as_str());
    let line_no = caps.name("line")?.as_str().parse::<u64>().ok();
    let col_no = caps.name("col")?.as_str().parse::<u64>().ok();
    let rule_id = caps.name("rule")?.as_str().to_owned();
    let (summary, inline_do) = split_do_instead(caps.name("msg")?.as_str());
    let do_instead = inline_do.unwrap_or_else(|| {
        synthesize_do_instead(SensorToolKind::Tsc, &rule_id, Some(&file), &summary)
    });
    Some(SensorDiagnostic {
        tool: SensorToolKind::Tsc,
        file: Some(file),
        line: line_no,
        column: col_no,
        rule_id,
        summary: cap_chars(&summary, 200),
        do_instead,
    })
}

pub(crate) fn try_parse_ah_guard(
    re: &SensorRegexes,
    sensor_id: &str,
    line: &str,
) -> Option<SensorDiagnostic> {
    let lower = line.to_ascii_lowercase();
    let is_ah = lower.contains("[ah guard]")
        || lower.contains("[ah]")
        || lower.contains("pretooluse deny")
        || (sensor_id.to_ascii_lowercase().contains("ah") && lower.contains("deny"));
    if !is_ah {
        return None;
    }
    let rule_id = re
        .ah_rule
        .captures(line)
        .and_then(|c| c.get(1).or_else(|| c.get(2)))
        .map_or_else(
            || "ah-guard/pre-tool-use-deny".to_owned(),
            |m| m.as_str().to_owned(),
        );
    let (summary, inline_do) = split_do_instead(line);
    let do_instead = inline_do.unwrap_or_else(|| {
        synthesize_do_instead(SensorToolKind::AegisGuard, &rule_id, None, &summary)
    });
    Some(SensorDiagnostic {
        tool: SensorToolKind::AegisGuard,
        file: extract_mentioned_path(line),
        line: None,
        column: None,
        rule_id,
        summary: cap_chars(&summary, 200),
        do_instead,
    })
}

pub(crate) fn try_parse_oxlint_inline(re: &SensorRegexes, line: &str) -> Option<SensorDiagnostic> {
    let caps = re.oxlint_inline.captures(line)?;
    let file = normalize_rel_path(caps.name("file")?.as_str());
    let line_no = caps.name("line")?.as_str().parse::<u64>().ok();
    let col_no = caps.name("col")?.as_str().parse::<u64>().ok();
    let rule_id = caps.name("rule")?.as_str().to_owned();
    let (summary, inline_do) = split_do_instead(caps.name("msg")?.as_str());
    let do_instead = inline_do.unwrap_or_else(|| {
        synthesize_do_instead(SensorToolKind::Oxlint, &rule_id, Some(&file), &summary)
    });
    Some(SensorDiagnostic {
        tool: SensorToolKind::Oxlint,
        file: Some(file),
        line: line_no,
        column: col_no,
        rule_id,
        summary: cap_chars(&summary, 200),
        do_instead,
    })
}

pub(crate) fn try_parse_oxlint_block(
    re: &SensorRegexes,
    window: &[&str],
) -> Option<(SensorDiagnostic, usize)> {
    let head = re.oxlint_header.captures(window.first()?.trim_end())?;
    let rule_id = head.name("rule")?.as_str().to_owned();
    let mut msg = head.name("msg")?.as_str().trim().to_owned();
    let mut file = None;
    let mut line_no = None;
    let mut col_no = None;
    let mut help_text = None;
    let mut consumed = 1usize;

    for (offset, raw) in window.iter().enumerate().take(window.len().min(8)).skip(1) {
        let trimmed = raw.trim();
        if let Some(loc) = re.oxlint_box_loc.captures(trimmed) {
            file = loc.name("file").map(|m| normalize_rel_path(m.as_str()));
            line_no = loc
                .name("line")
                .and_then(|m| m.as_str().parse::<u64>().ok());
            col_no = loc.name("col").and_then(|m| m.as_str().parse::<u64>().ok());
            consumed = offset + 1;
        } else if let Some(rest) = trimmed.strip_prefix("help:") {
            help_text = Some(rest.trim().to_owned());
            consumed = offset + 1;
        } else if trimmed.contains("Do instead:") {
            msg.push(' ');
            msg.push_str(trimmed);
            consumed = offset + 1;
        }
    }

    let (summary, inline_do) = split_do_instead(&msg);
    let do_instead = inline_do.or(help_text).unwrap_or_else(|| {
        synthesize_do_instead(SensorToolKind::Oxlint, &rule_id, file.as_deref(), &summary)
    });
    Some((
        SensorDiagnostic {
            tool: SensorToolKind::Oxlint,
            file,
            line: line_no,
            column: col_no,
            rule_id,
            summary: cap_chars(&summary, 200),
            do_instead,
        },
        consumed,
    ))
}

pub(crate) fn try_parse_cargo_block(
    re: &SensorRegexes,
    window: &[&str],
) -> Option<(SensorDiagnostic, usize)> {
    let head = re.cargo_header.captures(window.first()?.trim_end())?;
    let msg_raw = head.name("msg")?.as_str().trim();
    if msg_raw.starts_with("could not compile") || msg_raw.starts_with("aborting due to") {
        return None;
    }
    let mut rule_id = head
        .name("rule")
        .map_or_else(|| "cargo/diagnostic".to_owned(), |m| m.as_str().to_owned());
    let mut file = None;
    let mut line_no = None;
    let mut col_no = None;
    let mut help_line = None;
    let mut consumed = 1usize;

    for (offset, raw) in window.iter().enumerate().take(window.len().min(10)).skip(1) {
        let trimmed = raw.trim();
        if offset > 1 && re.cargo_header.is_match(trimmed) {
            break;
        }
        if file.is_none()
            && let Some(arr) = re.cargo_arrow.captures(trimmed)
        {
            file = arr.name("file").map(|m| normalize_rel_path(m.as_str()));
            line_no = arr
                .name("line")
                .and_then(|m| m.as_str().parse::<u64>().ok());
            col_no = arr.name("col").and_then(|m| m.as_str().parse::<u64>().ok());
            consumed = offset + 1;
        }
        if let Some(lint_cap) = re.cargo_lint.captures(trimmed)
            && let Some(lint) = lint_cap.name("lint")
        {
            lint.as_str().clone_into(&mut rule_id);
            consumed = offset + 1;
        }
        if let Some(help) = trimmed.strip_prefix("= help:") {
            help_line = Some(help.trim().to_owned());
            consumed = offset + 1;
        }
    }
    file.as_ref()?;
    let (summary, inline_do) = split_do_instead(msg_raw);
    let do_instead = inline_do.or(help_line).unwrap_or_else(|| {
        synthesize_do_instead(SensorToolKind::Cargo, &rule_id, file.as_deref(), &summary)
    });
    Some((
        SensorDiagnostic {
            tool: SensorToolKind::Cargo,
            file,
            line: line_no,
            column: col_no,
            rule_id,
            summary: cap_chars(&summary, 200),
            do_instead,
        },
        consumed,
    ))
}

pub(crate) fn try_parse_vitest_block(
    re: &SensorRegexes,
    window: &[&str],
) -> Option<(SensorDiagnostic, usize)> {
    let head = re.vitest_fail.captures(window.first()?.trim_end())?;
    let mut file = normalize_rel_path(head.name("file")?.as_str());
    let mut summary = head.name("msg").map_or_else(
        || format!("Test suite failed in {file}"),
        |m| m.as_str().trim().to_owned(),
    );
    let mut line_no = None;
    let mut col_no = None;
    let mut consumed = 1usize;

    for (offset, raw) in window.iter().enumerate().take(window.len().min(10)).skip(1) {
        let trimmed = raw.trim();
        if re.vitest_fail.is_match(trimmed) {
            break;
        }
        if (trimmed.starts_with("AssertionError:") || trimmed.starts_with("Error:"))
            && !summary.contains(':')
        {
            summary = format!("{summary} — {trimmed}");
            consumed = offset + 1;
        }
        if line_no.is_none()
            && let Some(loc) = re.vitest_loc.captures(trimmed)
        {
            if let Some(f) = loc.name("file") {
                file = normalize_rel_path(f.as_str());
            }
            line_no = loc
                .name("line")
                .and_then(|m| m.as_str().parse::<u64>().ok());
            col_no = loc.name("col").and_then(|m| m.as_str().parse::<u64>().ok());
            consumed = offset + 1;
        }
    }
    let do_instead = synthesize_do_instead(
        SensorToolKind::Vitest,
        "vitest/assertion",
        Some(&file),
        &summary,
    );
    Some((
        SensorDiagnostic {
            tool: SensorToolKind::Vitest,
            file: Some(file),
            line: line_no,
            column: col_no,
            rule_id: "vitest/assertion".to_owned(),
            summary: cap_chars(&summary, 200),
            do_instead,
        },
        consumed,
    ))
}

pub(crate) fn split_do_instead(msg: &str) -> (String, Option<String>) {
    if let Some(idx) = msg.find("Do instead:") {
        let before = msg[..idx]
            .trim()
            .trim_end_matches(['.', ';', '—', '-'])
            .trim();
        let after = msg[idx + "Do instead:".len()..].trim();
        let summary = if before.is_empty() {
            msg.trim().to_owned()
        } else {
            before.to_owned()
        };
        let guidance = (!after.is_empty()).then(|| cap_chars(after, 240));
        (summary, guidance)
    } else {
        (msg.trim().to_owned(), None)
    }
}

fn normalize_rel_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_owned()
}

fn extract_mentioned_path(line: &str) -> Option<String> {
    for token in line.split_whitespace() {
        let cleaned =
            token.trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | ',' | ';' | '(' | ')'));
        if (cleaned.starts_with(".harness/") || cleaned.contains('/')) && !cleaned.contains("://") {
            return Some(normalize_rel_path(cleaned));
        }
    }
    None
}
