#![forbid(unsafe_code)]
//! Repo-map Markdown link scanner and modular skill discovery helpers for [`crate::context_pack`].

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::workflow_board_diff_glob::{normalize_rel, read_worktree_file_digest};
use crate::workflow_board_fs::{is_git_segment, is_symlink_or_reparse_point};
use crate::workflow_board_render::parse_stored_spec_fields;

const OVERSIZED_INPUT_FILE_BYTES: u64 = 128 * 1024;
const SKILL_ROOTS: &[&str] = &[".agents/skills", ".claude/skills", ".legion-cli/skills"];

/// Inspects root `AGENTS.md` / `CLAUDE.md` line count and broken relative links.
pub(crate) fn inspect_repo_map(
    ws_root: &Path,
    budget_lines: u64,
) -> (Option<String>, u64, Vec<String>, Vec<String>) {
    let Some(canonical_root) = fs::canonicalize(ws_root).ok() else {
        return (None, 0, Vec::new(), Vec::new());
    };
    let mut chosen: Option<(&str, String)> = None;
    for name in ["AGENTS.md", "CLAUDE.md"] {
        let path = canonical_root.join(name);
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !is_symlink_or_reparse_point(&meta)
            && meta.is_file()
            && let Ok(text) = fs::read_to_string(&path)
        {
            chosen = Some((name, text));
            break;
        }
    }
    let Some((map_name, content)) = chosen else {
        return (
            None,
            0,
            Vec::new(),
            vec![
                "No root AGENTS.md or CLAUDE.md repo map found; agents lack progressive-disclosure index."
                    .to_owned(),
            ],
        );
    };

    let lines = u64::try_from(content.lines().count()).unwrap_or(u64::MAX);
    let mut warnings = Vec::new();
    if lines > budget_lines {
        warnings.push(format!(
            "{map_name} is {lines} lines (exceeds {budget_lines}-line progressive-disclosure budget); move detailed references into docs/ or skills."
        ));
    }
    let broken = find_broken_markdown_links(&canonical_root, &content);
    if !broken.is_empty() {
        warnings.push(format!(
            "{map_name} contains {} broken relative link(s) that may cause stale retrieval.",
            broken.len()
        ));
    }
    (Some(map_name.to_owned()), lines, broken, warnings)
}

/// Scans Markdown inline links `[label](target)` and returns sorted non-existent relative targets.
#[must_use]
pub fn find_broken_markdown_links(canonical_ws_root: &Path, markdown: &str) -> Vec<String> {
    let mut broken = BTreeSet::new();
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for raw_target in extract_inline_link_targets(line) {
            if let Some(rel) = normalize_markdown_link_target(canonical_ws_root, raw_target)
                && !canonical_ws_root.join(&rel).exists()
            {
                broken.insert(rel);
            }
        }
    }
    broken.into_iter().collect()
}

fn extract_inline_link_targets(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b']' && bytes[i + 1] == b'(' {
            let start = i + 2;
            if let Some(rel_end) = line[start..].find(')') {
                let inside = line[start..start + rel_end].trim();
                let target = inside.split_whitespace().next().unwrap_or("");
                if !target.is_empty() {
                    out.push(target.trim_matches(['<', '>']));
                }
                i = start + rel_end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn normalize_markdown_link_target(canonical_ws_root: &Path, raw: &str) -> Option<String> {
    let without_anchor = raw.split('#').next().unwrap_or("").trim();
    if without_anchor.is_empty()
        || without_anchor.starts_with("http://")
        || without_anchor.starts_with("https://")
        || without_anchor.starts_with("mailto:")
        || without_anchor.starts_with("conversation://")
        || without_anchor.starts_with("data:")
        || without_anchor.contains(['<', '>', '*', '{'])
    {
        return None;
    }
    if let Some(file_uri_rest) = without_anchor.strip_prefix("file:///") {
        let candidate = PathBuf::from(file_uri_rest.replace('/', std::path::MAIN_SEPARATOR_STR));
        let root_str = canonical_ws_root
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/")
            .to_ascii_lowercase();
        let cand_str = candidate.to_string_lossy().replace('\\', "/");
        if let Some(idx) = cand_str.to_ascii_lowercase().find(&root_str) {
            let suffix = cand_str[idx + root_str.len()..].trim_start_matches('/');
            return (!suffix.is_empty()).then(|| suffix.to_owned());
        }
        return None;
    }
    if without_anchor.contains("://")
        || without_anchor.starts_with('/')
        || without_anchor.contains(':')
    {
        return None;
    }
    let norm = normalize_rel(without_anchor);
    if norm.is_empty()
        || norm
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == ".." || is_git_segment(seg))
    {
        return None;
    }
    Some(norm)
}

/// Discovers workspace skills under `.agents/skills`, `.claude/skills`, and `.legion-cli/skills`.
#[must_use]
pub fn discover_workspace_skills(ws_root: &Path) -> Vec<String> {
    let mut skills = BTreeSet::new();
    for rel_root in SKILL_ROOTS {
        let dir = ws_root.join(rel_root);
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(child_meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_symlink_or_reparse_point(&child_meta) || !child_meta.is_dir() {
                continue;
            }
            let skill_md = path.join("SKILL.md");
            if fs::symlink_metadata(&skill_md)
                .is_ok_and(|m| !is_symlink_or_reparse_point(&m) && m.is_file())
            {
                let name = entry.file_name().to_string_lossy().trim().to_owned();
                if !name.is_empty() {
                    skills.insert(name);
                }
            }
        }
    }
    skills.into_iter().collect()
}

pub(crate) fn inspect_card_staleness_and_poisoning(
    ws_root: &Path,
    exec: &legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail,
    stale_set: &mut BTreeSet<String>,
    warnings: &mut Vec<String>,
) {
    let fields = parse_stored_spec_fields(&exec.planning.card_detail.card.spec_json);
    for src in &fields.source_input_digests {
        let current = read_worktree_file_digest(ws_root, &src.path);
        if current.as_deref() != Some(src.digest.as_str()) {
            stale_set.insert(src.path.clone());
        }
        if let Ok(meta) = fs::symlink_metadata(ws_root.join(&src.path))
            && meta.len() > OVERSIZED_INPUT_FILE_BYTES
        {
            warnings.push(format!(
                "Input source `{}` is {} bytes; prefer file:line excerpts over full-file dumps.",
                src.path,
                meta.len()
            ));
        }
    }
    let stale_checks = exec
        .check_receipts
        .iter()
        .filter(|r| r.status == "stale" || r.stale_reason.is_some())
        .count();
    if stale_checks > 0 {
        warnings.push(format!(
            "{stale_checks} check receipt(s) are stale relative to the current workspace snapshot."
        ));
    }
}
