#![forbid(unsafe_code)]
//! Unified diff templates and confined workspace patch application for Compound ("Codify")
//! `LessonProposal` target artifacts (`agents_md`, `oxlint_rule`, `aegis_policy`,
//! `aegis_fixture`, `skill`, `eval_case`).

use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::workbench::{
    LessonTargetKind, WorkbenchRequestError, WorkbenchRequestErrorCode,
    is_valid_workbench_relative_path,
};
use serde_json::json;
use uuid::Uuid;

use crate::context_pack::internal_wb;
use crate::workflow_board_fs::{is_git_segment, is_symlink_or_reparse_point};

/// Sanitizes an arbitrary identifier into a safe kebab-case slug (`[a-z0-9-]+`).
#[must_use]
pub fn slugify_lesson_key(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "codified-rule".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Returns the default workspace-relative destination path for `(target_kind, slug)`.
#[must_use]
pub fn default_target_path(target_kind: LessonTargetKind, slug: &str) -> String {
    let clean = slugify_lesson_key(slug);
    match target_kind {
        LessonTargetKind::AgentsMd => "AGENTS.md".to_owned(),
        LessonTargetKind::OxlintRule => format!("oxlint-plugin-legioncode/rules/{clean}.ts"),
        LessonTargetKind::AegisPolicy => ".harness/policy.json".to_owned(),
        LessonTargetKind::AegisFixture => format!(".harness/hook_tests/{clean}.json"),
        LessonTargetKind::Skill => format!(".agents/skills/{clean}/SKILL.md"),
        LessonTargetKind::EvalCase => format!("evals/workflow-board/cases/{clean}.json"),
    }
}

/// Synthesizes a reviewable unified diff for `target_kind` with explicit `"Do instead:"` agent guidance.
#[must_use]
pub fn render_lesson_unified_diff(
    target_kind: LessonTargetKind,
    target_path: &str,
    slug: &str,
    title: &str,
    do_instead: &str,
) -> String {
    let rule_slug = slugify_lesson_key(slug);
    let body = match target_kind {
        LessonTargetKind::AgentsMd => {
            format!("\n## Codified Rule ({rule_slug})\n- **{title}**: Do instead: {do_instead}\n")
        }
        LessonTargetKind::OxlintRule => format!(
            "/**\n * Codified Oxlint rule: {title}\n */\nexport default {{\n  meta: {{\n    type: \"problem\",\n    docs: {{ description: {title:?} }},\n    messages: {{\n      violation: \"{title}. Do instead: {do_instead}\",\n    }},\n  }},\n  create(_context) {{\n    return {{}};\n  }},\n}};\n"
        ),
        LessonTargetKind::AegisPolicy => {
            let val = json!({
                "ruleId": rule_slug,
                "verdict": "deny",
                "pattern": rule_slug,
                "reason": format!("{title}. Do instead: {do_instead}"),
            });
            serde_json::to_string_pretty(&val).unwrap_or_default() + "\n"
        }
        LessonTargetKind::AegisFixture => {
            let val = json!({
                "id": format!("fixture-{rule_slug}"),
                "ruleId": rule_slug,
                "expectedVerdict": "deny",
                "doInstead": do_instead,
            });
            serde_json::to_string_pretty(&val).unwrap_or_default() + "\n"
        }
        LessonTargetKind::Skill => format!(
            "---\nname: {rule_slug}\ndescription: {title}\n---\n\n# {title}\n\nDo instead: {do_instead}\n"
        ),
        LessonTargetKind::EvalCase => {
            let val = json!({
                "id": format!("codify-{rule_slug}"),
                "title": title,
                "expectedGuidance": format!("Do instead: {do_instead}"),
            });
            serde_json::to_string_pretty(&val).unwrap_or_default() + "\n"
        }
    };
    wrap_as_unified_diff(
        target_path,
        &body,
        matches!(target_kind, LessonTargetKind::AgentsMd),
    )
}

/// Ensures `raw_diff` is formatted as a reviewable unified diff targeting `target_path`.
#[must_use]
pub fn ensure_unified_diff_format(target_path: &str, raw_diff: &str) -> String {
    let trimmed = raw_diff.trim_end();
    if trimmed.starts_with("--- ") && trimmed.contains("+++ ") {
        return format!("{trimmed}\n");
    }
    wrap_as_unified_diff(target_path, raw_diff, false)
}

fn wrap_as_unified_diff(target_path: &str, added_body: &str, append_mode: bool) -> String {
    let lines: Vec<&str> = added_body.lines().collect();
    let count = lines.len().max(1);
    let old_hdr = if append_mode {
        format!("--- a/{target_path}")
    } else {
        "--- /dev/null".to_owned()
    };
    let mut diff = format!("{old_hdr}\n+++ b/{target_path}\n@@ -0,0 +1,{count} @@\n");
    if lines.is_empty() {
        diff.push_str("+\n");
    } else {
        for line in lines {
            diff.push('+');
            diff.push_str(line);
            diff.push('\n');
        }
    }
    diff
}

/// Applies an approved `proposed_diff` to `target_path` strictly inside `ws_root`,
/// rejecting symlinks, reparse points, `.git`, and credential files.
pub fn apply_approved_lesson_to_workspace(
    ws_root: &Path,
    target_kind: LessonTargetKind,
    target_path: &str,
    proposed_diff: &str,
) -> Result<PathBuf, WorkbenchRequestError> {
    validate_codify_target_path(target_path)?;
    let (canonical_root, parent_dir, file_name) =
        ensure_confined_target_parent(ws_root, target_path)?;
    let target_file = parent_dir.join(&file_name);
    if let Ok(meta) = fs::symlink_metadata(&target_file)
        && is_symlink_or_reparse_point(&meta)
    {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            format!("Refusing to overwrite symlinked target `{target_path}`"),
        ));
    }

    let additions = extract_diff_added_text(proposed_diff);
    let next_contents = if target_file.is_file() {
        let existing = fs::read_to_string(&target_file).map_err(|e| internal_wb(e.to_string()))?;
        merge_into_existing_file(target_kind, &existing, &additions)
    } else {
        additions
    };

    let tmp_path = parent_dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4().simple()));
    fs::write(&tmp_path, next_contents.as_bytes()).map_err(|e| internal_wb(e.to_string()))?;
    fs::rename(&tmp_path, &target_file).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        internal_wb(format!("Failed writing `{target_path}`: {e}"))
    })?;
    let canonical_target =
        fs::canonicalize(&target_file).map_err(|e| internal_wb(e.to_string()))?;
    if canonical_target.strip_prefix(&canonical_root).is_err() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            format!("Target `{target_path}` escaped workspace root"),
        ));
    }
    Ok(canonical_target)
}

/// Validates that `target_path` is a safe workspace-relative path without `.git` or secret extensions.
pub fn validate_codify_target_path(target_path: &str) -> Result<(), WorkbenchRequestError> {
    if !is_valid_workbench_relative_path(target_path) {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::InvalidInput,
            format!("Invalid relative targetPath `{target_path}`"),
        ));
    }
    for seg in target_path.split('/') {
        let lower = seg.to_ascii_lowercase();
        let secret_ext = Path::new(seg)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pem") || e.eq_ignore_ascii_case("key"));
        if is_git_segment(seg) || lower == ".env" || lower.starts_with(".env.") || secret_ext {
            return Err(WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::PolicyDenied,
                format!("Refusing protected or credential targetPath `{target_path}`"),
            ));
        }
    }
    Ok(())
}

fn ensure_confined_target_parent(
    ws_root: &Path,
    target_path: &str,
) -> Result<(PathBuf, PathBuf, String), WorkbenchRequestError> {
    let root_meta = fs::symlink_metadata(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    if is_symlink_or_reparse_point(&root_meta) || !root_meta.is_dir() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Workspace root is missing or is a symlink/reparse point",
        ));
    }
    let canonical_root = fs::canonicalize(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    let segs: Vec<&str> = target_path.split('/').collect();
    let (file_seg, dir_segs) = segs.split_last().ok_or_else(|| {
        WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidInput, "Empty targetPath")
    })?;

    let mut cur = canonical_root.clone();
    for seg in dir_segs {
        cur.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
                return Err(WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::PolicyDenied,
                    format!("Refusing symlink or non-directory segment `{seg}` in `{target_path}`"),
                ));
            }
        } else {
            fs::create_dir_all(&cur).map_err(|e| internal_wb(e.to_string()))?;
        }
    }
    let canonical_parent = fs::canonicalize(&cur).map_err(|e| internal_wb(e.to_string()))?;
    if canonical_parent.strip_prefix(&canonical_root).is_err() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            format!("Parent of `{target_path}` escapes workspace root"),
        ));
    }
    Ok((canonical_root, canonical_parent, (*file_seg).to_owned()))
}

fn extract_diff_added_text(proposed_diff: &str) -> String {
    let has_diff_headers = proposed_diff
        .lines()
        .any(|l| l.starts_with("+++ ") || l.starts_with("@@ "));
    if !has_diff_headers {
        let mut plain = String::new();
        for line in proposed_diff.lines() {
            plain.push_str(line.strip_prefix('+').unwrap_or(line));
            plain.push('\n');
        }
        return plain;
    }
    let mut out = String::new();
    for line in proposed_diff.lines() {
        if line.starts_with("+++ ") || line.starts_with("--- ") || line.starts_with("@@ ") {
            continue;
        }
        if let Some(added) = line.strip_prefix('+') {
            out.push_str(added);
            out.push('\n');
        }
    }
    out
}

fn merge_into_existing_file(
    target_kind: LessonTargetKind,
    existing: &str,
    additions: &str,
) -> String {
    if target_kind == LessonTargetKind::AegisPolicy
        && let (Ok(mut base_val), Ok(added_override)) = (
            serde_json::from_str::<serde_json::Value>(existing),
            serde_json::from_str::<serde_json::Value>(additions.trim()),
        )
        && let Some(obj) = base_val.as_object_mut()
    {
        let arr = obj
            .entry("overrides".to_owned())
            .or_insert_with(|| json!([]));
        if let Some(vec) = arr.as_array_mut() {
            vec.push(added_override);
            if let Ok(pretty) = serde_json::to_string_pretty(&base_val) {
                return format!("{pretty}\n");
            }
        }
    }
    if target_kind == LessonTargetKind::AgentsMd {
        if existing.contains(additions.trim()) {
            return existing.to_owned();
        }
        let mut combined = existing.trim_end().to_owned();
        combined.push_str("\n\n");
        combined.push_str(additions.trim_start());
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
        return combined;
    }
    additions.to_owned()
}
