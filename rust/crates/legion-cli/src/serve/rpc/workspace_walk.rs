//! Gitignore-aware workspace file/directory traversal shared by listing and search handlers.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::projects_files::is_git_segment;

const MAX_WALK_ENTRIES: usize = 15_000;

pub(crate) async fn collect_workspace_entries(root: &Path) -> (Vec<Value>, bool, usize) {
    if git::repository_kind(root) != git::RepositoryKind::NonGit {
        return git::collect(root).await;
    }

    let mut out = Vec::new();
    let mut skipped = 0_usize;
    let mut truncated = false;
    walk_dir_recursive(root, root, &mut out, &mut skipped, &mut truncated, &mut 0);
    (out, truncated, skipped)
}

fn walk_dir_recursive(
    root: &Path,
    dir: &Path,
    out: &mut Vec<Value>,
    skipped: &mut usize,
    truncated: &mut bool,
    pending: &mut usize,
) {
    let available = MAX_WALK_ENTRIES.saturating_sub(out.len() + *pending);
    let entries = directory_candidates(dir, available, skipped, truncated);
    *pending += entries.len();
    let mut remaining = entries.len();
    for entry in entries {
        *pending -= 1;
        remaining -= 1;
        if out.len() >= MAX_WALK_ENTRIES {
            *pending -= remaining;
            *truncated = true;
            return;
        }
        let path = entry.path();
        let Some(rel_str) = portable_relative(root, &path) else {
            *skipped += 1;
            *truncated = true;
            continue;
        };
        let Ok(metadata) = fs::metadata(&path) else {
            *skipped += 1;
            *truncated = true;
            continue;
        };
        if metadata.is_dir() {
            out.push(make_entry(&rel_str, "directory"));
            walk_dir_recursive(root, &path, out, skipped, truncated, pending);
        } else if metadata.is_file() {
            out.push(make_entry(&rel_str, "file"));
        }
        debug_assert!(out.len() + *pending <= MAX_WALK_ENTRIES);
    }
}

fn directory_candidates(
    dir: &Path,
    available: usize,
    skipped: &mut usize,
    truncated: &mut bool,
) -> Vec<fs::DirEntry> {
    let mut entries = Vec::new();
    let Ok(source) = fs::read_dir(dir) else {
        *skipped += 1;
        *truncated = true;
        return entries;
    };
    for next in source {
        let Ok(entry) = next else {
            *skipped += 1;
            *truncated = true;
            continue;
        };
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| !name.contains('\\')) else {
            *skipped += 1;
            *truncated = true;
            continue;
        };
        if is_git_segment(name) || name == "node_modules" {
            continue;
        }
        if entries.len() >= available {
            *truncated = true;
            break;
        }
        entries.push(entry);
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    entries
}

fn portable_relative(root: &Path, path: &Path) -> Option<String> {
    let components = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|component| {
            let std::path::Component::Normal(name) = component else {
                return None;
            };
            name.to_str()
                .filter(|name| !name.is_empty() && !name.contains('\\'))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(components.join("/"))
}

fn make_entry(rel: &str, kind: &str) -> Value {
    let parent = rel
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .filter(|parent| !parent.is_empty());
    match parent {
        Some(p) => json!({ "path": rel, "kind": kind, "parentPath": p }),
        None => json!({ "path": rel, "kind": kind }),
    }
}

#[path = "workspace_walk_git.rs"]
mod git;

#[cfg(test)]
#[path = "workspace_walk_tests.rs"]
mod tests;
