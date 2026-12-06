//! Target path resolution for signed `assets.createUrl` resources.

use std::fs;
use std::path::{Component, Path, PathBuf};

use legion_contracts::ids::ThreadId;
use legion_orchestrator::projections::{WireProject, query_wire_projects};
use legion_persistence::project_store::resolve_project_favicon as resolve_workspace_favicon_candidate;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::{Value, json};

use super::projects_files::is_git_segment;
use super::{AppState, rpc_fail_obj};

const PROJECT_FAVICON_FALLBACK: &str = "project-favicon-missing";
const PROJECT_FAVICON_EXTENSIONS: &[&str] = &[
    ".avif", ".bmp", ".gif", ".ico", ".heic", ".heif", ".jpeg", ".jpg", ".png", ".svg", ".tif",
    ".tiff", ".webp", ".icns",
];

fn pick_str<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| val.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn sanitize_url_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_whitespace() || matches!(c, '/' | '\\' | '?' | '#') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "asset".to_owned()
    } else {
        cleaned
    }
}

fn default_workspace_root(state: &AppState) -> PathBuf {
    state
        .runtime_http
        .allowed_workspace_roots
        .first()
        .cloned()
        .unwrap_or_else(|| state.paths.state_dir.clone())
}

fn resolve_thread_root(state: &AppState, thread_id: Option<&str>) -> PathBuf {
    let projects = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .ok()
        .and_then(|conn| query_wire_projects(&conn).ok())
        .map_or_default(|snap| snap.projects);
    if let Some(tid) = thread_id
        && let Ok(parsed) = ThreadId::new(tid)
        && let Ok(decider) = state.orchestrator.load_thread_state(&parsed)
        && let Some(thread) = decider.thread
    {
        if let Some(wt) = thread.worktree_path.filter(|s| !s.trim().is_empty()) {
            return PathBuf::from(wt);
        }
        if let Some(proj) = projects.iter().find(|p| p.id == thread.project_id.as_str()) {
            return PathBuf::from(&proj.workspace_root);
        }
    }
    default_workspace_root(state)
}

fn is_project_favicon_path(path: &str) -> bool {
    if path.is_empty() || path.contains('\0') {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    PROJECT_FAVICON_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn find_active_project_for_cwd(state: &AppState, cwd: &Path) -> Option<WireProject> {
    let cwd_str = cwd.to_string_lossy();
    let canon_cwd = fs::canonicalize(cwd).ok();
    let projects = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .ok()
        .and_then(|conn| query_wire_projects(&conn).ok())
        .map_or_default(|snap| snap.projects);
    projects.into_iter().find(|p| {
        if p.workspace_root == cwd_str.as_ref() {
            return true;
        }
        if let Some(ref target_canon) = canon_cwd
            && let Ok(proj_canon) = fs::canonicalize(&p.workspace_root)
        {
            return &proj_canon == target_canon;
        }
        false
    })
}

fn resolve_confined_favicon_file(canonical_root: &Path, candidate: &Path) -> Option<PathBuf> {
    if !is_project_favicon_path(&candidate.to_string_lossy()) {
        return None;
    }
    let meta = fs::metadata(candidate).ok()?;
    if !meta.is_file() {
        return None;
    }
    let canonical_file = fs::canonicalize(candidate).ok()?;
    let rel = canonical_file.strip_prefix(canonical_root).ok()?;
    if rel.as_os_str().is_empty() {
        return None;
    }
    if rel.components().any(|comp| {
        matches!(
            comp,
            Component::Normal(part) if is_git_segment(&part.to_string_lossy())
        )
    }) {
        return None;
    }
    if !is_project_favicon_path(&canonical_file.to_string_lossy()) || !canonical_file.is_file() {
        return None;
    }
    Some(canonical_file)
}

fn missing_favicon_fallback(state: &AppState) -> (PathBuf, Option<String>) {
    (
        state
            .paths
            .state_dir
            .join("missing-assets")
            .join(PROJECT_FAVICON_FALLBACK),
        Some(PROJECT_FAVICON_FALLBACK.to_owned()),
    )
}

fn favicon_display_name(path: &Path) -> Option<String> {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_url_filename)
}

fn resolve_project_favicon(
    state: &AppState,
    resource: &Value,
) -> Result<(PathBuf, Option<String>), RpcExit> {
    let Some(cwd_str) = pick_str(resource, &["cwd", "workspaceRoot"]) else {
        return Err(rpc_fail_obj(json!({
            "_tag": "AssetWorkspaceContextNotFoundError",
            "resource": resource,
        })));
    };
    let Some(project) = find_active_project_for_cwd(state, Path::new(cwd_str)) else {
        return Err(rpc_fail_obj(json!({
            "_tag": "AssetWorkspaceContextNotFoundError",
            "resource": resource,
        })));
    };
    let Ok(canonical_root) = fs::canonicalize(&project.workspace_root) else {
        return Ok(missing_favicon_fallback(state));
    };
    if !canonical_root.is_dir() {
        return Ok(missing_favicon_fallback(state));
    }

    // Untrusted `resource.path` is only a cache-key hint and must never be resolved on disk.
    if let Some(configured) = project
        .favicon_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let candidate = Path::new(configured);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            canonical_root.join(candidate)
        };
        if let Some(resolved) = resolve_confined_favicon_file(&canonical_root, &joined) {
            let display = favicon_display_name(&resolved);
            return Ok((resolved, display));
        }
    }

    if let Some(candidate) = resolve_workspace_favicon_candidate(&canonical_root)
        && let Some(resolved) = resolve_confined_favicon_file(&canonical_root, &candidate)
    {
        let display = favicon_display_name(&resolved);
        return Ok((resolved, display));
    }

    Ok(missing_favicon_fallback(state))
}

fn attachment_not_found(resource: &Value) -> RpcExit {
    rpc_fail_obj(json!({
        "_tag": "AssetAttachmentNotFoundError",
        "resource": resource,
    }))
}

fn is_valid_attachment_id(id: &str) -> bool {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains(':')
        || id.contains('\0')
        || id.contains('.')
    {
        return false;
    }
    let mut comps = Path::new(id).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

fn resolve_attachment_target(
    state: &AppState,
    resource: &Value,
) -> Result<(PathBuf, Option<String>), RpcExit> {
    let Some(id) = pick_str(resource, &["attachmentId"]) else {
        return Err(attachment_not_found(resource));
    };
    if !is_valid_attachment_id(id) {
        return Err(attachment_not_found(resource));
    }
    let Ok(canonical_attachments_dir) = fs::canonicalize(&state.paths.attachments_dir) else {
        return Err(attachment_not_found(resource));
    };
    if !canonical_attachments_dir.is_dir() {
        return Err(attachment_not_found(resource));
    }
    let custom_name = pick_str(resource, &["fileName"]).map(sanitize_url_filename);
    let prefix = format!("{id}.");
    let Ok(entries) = fs::read_dir(&canonical_attachments_dir) else {
        return Err(attachment_not_found(resource));
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if s.ends_with(".part") || (s != id && !s.starts_with(&prefix)) {
            continue;
        }
        let Ok(canonical_file) = fs::canonicalize(entry.path()) else {
            continue;
        };
        let Ok(rel) = canonical_file.strip_prefix(&canonical_attachments_dir) else {
            continue;
        };
        if !rel.as_os_str().is_empty() && canonical_file.is_file() {
            return Ok((canonical_file, custom_name));
        }
    }
    Err(attachment_not_found(resource))
}

pub(crate) fn resolve_target_for_resource(
    state: &AppState,
    resource: &Value,
) -> Result<(PathBuf, Option<String>), RpcExit> {
    if !resource.is_object() {
        return Err(rpc_fail_obj(json!({
            "_tag": "AssetWorkspaceResolutionError",
            "resource": resource,
            "cause": "Invalid asset resource payload.",
        })));
    }
    let tag = pick_str(resource, &["_tag", "kind"]).unwrap_or("");
    let target = match tag {
        "project-favicon" => resolve_project_favicon(state, resource)?,
        "workspace-file" | "media-file" => {
            let root = pick_str(resource, &["workspaceRoot"]).map_or_else(
                || resolve_thread_root(state, pick_str(resource, &["threadId"])),
                PathBuf::from,
            );
            let rel = pick_str(resource, &["path", "baseRelativePath"]).unwrap_or("asset");
            let path = Path::new(rel);
            let resolved = if tag == "media-file" && path.is_absolute() {
                path.to_path_buf()
            } else {
                root.join(path)
            };
            let display = resolved
                .file_name()
                .and_then(|s| s.to_str())
                .map(sanitize_url_filename);
            (resolved, display)
        }
        "draft-workspace-file" => {
            let cwd = pick_str(resource, &["cwd", "workspaceRoot"])
                .map_or_else(|| default_workspace_root(state), PathBuf::from);
            let rel = pick_str(resource, &["path", "baseRelativePath"]).unwrap_or("asset");
            let path = Path::new(rel);
            let resolved = if path.is_absolute() {
                path.to_path_buf()
            } else {
                cwd.join(path)
            };
            let display = resolved
                .file_name()
                .and_then(|s| s.to_str())
                .map(sanitize_url_filename);
            (resolved, display)
        }
        "attachment" => resolve_attachment_target(state, resource)?,
        _ => (
            state.paths.state_dir.join("missing-assets").join("asset"),
            Some("asset".to_owned()),
        ),
    };
    Ok(target)
}
