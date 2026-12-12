use legion_persistence::project_store::ProjectRecord;
use serde_json::{Value, json};

pub(crate) fn project_to_wire(p: &ProjectRecord) -> Value {
    let scripts: Value = serde_json::from_str(&p.scripts_json).unwrap_or_else(|_| json!([]));
    let model: Value = p
        .default_model_selection_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let icon: Value = p
        .project_icon_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let non_empty = |opt: &Option<String>| {
        opt.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or(Value::Null, Value::from)
    };
    json!({
        "id": p.id,
        "title": p.title,
        "workspaceRoot": p.workspace_root,
        "defaultModelSelection": model,
        "defaultThreadEnvMode": non_empty(&p.default_thread_env_mode),
        "autoPull": p.auto_pull,
        "faviconPath": non_empty(&p.favicon_path),
        "projectIcon": icon,
        "scripts": scripts,
        "pinnedAt": non_empty(&p.pinned_at),
        "archivedAt": non_empty(&p.archived_at),
        "createdAt": p.created_at,
        "updatedAt": p.updated_at,
        "deletedAt": non_empty(&p.deleted_at),
    })
}
