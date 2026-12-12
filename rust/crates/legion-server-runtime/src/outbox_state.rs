//! Read/projection loading & UTC timestamp helpers for `RuntimeOutboxExecutor`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use legion_contracts::ids::{CheckpointId, CheckpointScopeId, MessageId, RunId, ThreadId};
use legion_contracts::orchestration::{
    AppThread, Checkpoint, ConversationMessage, Run, RunAttempt,
};
use legion_orchestrator::sink::projection_apply::{
    load_thread_messages, load_thread_projection, load_thread_runs,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use rusqlite::Connection;

use crate::error::ServerRuntimeError;

/// Snapshot of a thread's state extracted from `Orchestrator` events and projections.
#[derive(Debug, Clone)]
pub(crate) struct LoadedThreadContext {
    pub thread: AppThread,
    pub runs: Vec<Run>,
    pub attempts: Vec<RunAttempt>,
    pub messages_by_id: BTreeMap<String, ConversationMessage>,
    pub checkpoints_by_id: BTreeMap<String, Checkpoint>,
    pub scope_ids: Vec<CheckpointScopeId>,
    pub latest_checkpoint_by_scope: BTreeMap<String, Checkpoint>,
    pub next_item_ordinal: u64,
}

impl LoadedThreadContext {
    pub fn load(conn: &Connection, thread_id: &ThreadId) -> Result<Self, ServerRuntimeError> {
        let thread = load_thread_projection(conn, thread_id)?.ok_or_else(|| {
            ServerRuntimeError::NotFound(format!("thread `{thread_id}` not found"))
        })?;
        let messages_by_id = load_thread_messages(conn, thread_id)?
            .into_iter()
            .map(|(id, msg)| (id.as_str().to_owned(), msg))
            .collect();
        let fetch = |sql: &str| -> rusqlite::Result<Vec<String>> {
            conn.prepare_cached(sql)?
                .query_map([thread_id.as_str()], |row| row.get(0))?
                .collect()
        };
        let attempts = fetch(
            "SELECT payload_json FROM orchestration_v2_projection_run_attempts
             WHERE thread_id=?1 ORDER BY attempt_ordinal",
        )?
        .into_iter()
        .map(|raw| serde_json::from_str::<RunAttempt>(&raw))
        .collect::<Result<Vec<_>, _>>()?;
        let mut checkpoints_by_id = BTreeMap::new();
        let mut scope_ids = Vec::new();
        let mut latest_checkpoint_by_scope = BTreeMap::new();
        // Root aliases could collide before scoped captures. Preserve per-thread history for recovery.
        for raw in fetch("SELECT payload_json FROM orchestration_v2_projection_checkpoints
             WHERE thread_id=?1 AND scope_id!='root'
             UNION ALL SELECT payload_json FROM orchestration_events WHERE stream_id=?1
               AND event_type='checkpoint.captured' AND json_extract(payload_json,'$.scopeId')='root'")? {
            let cp: Checkpoint = serde_json::from_str(&raw)?;
            let scope = cp.scope_id.as_str().to_owned();
            if latest_checkpoint_by_scope.get(&scope).is_none_or(|prev: &Checkpoint| cp.ordinal_within_scope >= prev.ordinal_within_scope) {
                latest_checkpoint_by_scope.insert(scope, cp.clone());
            }
            checkpoints_by_id.insert(cp.id.as_str().to_owned(), cp);
        }
        for id in fetch(
            "SELECT scope_id FROM orchestration_v2_projection_checkpoint_scopes WHERE thread_id=?1",
        )? {
            scope_ids.push(
                CheckpointScopeId::new(id)
                    .map_err(|err| ServerRuntimeError::Persistence(err.to_string()))?,
            );
        }
        let max_item_ordinal: u64 = conn.query_row(
            "SELECT coalesce(max(ordinal),0) FROM orchestration_v2_projection_turn_items WHERE thread_id=?1",
            [thread_id.as_str()], |row| row.get(0))?;
        Ok(Self {
            thread,
            runs: load_thread_runs(conn, thread_id)?,
            attempts,
            messages_by_id,
            checkpoints_by_id,
            scope_ids,
            latest_checkpoint_by_scope,
            next_item_ordinal: max_item_ordinal.saturating_add(1),
        })
    }

    pub fn find_run(&self, run_id: &RunId) -> Result<&Run, ServerRuntimeError> {
        self.runs
            .iter()
            .find(|r| &r.id == run_id)
            .ok_or_else(|| ServerRuntimeError::NotFound(format!("run `{run_id}` not found")))
    }

    pub fn find_attempt(&self, run: &Run) -> Option<RunAttempt> {
        if let Some(ref aid) = run.active_attempt_id
            && let Some(found) = self.attempts.iter().find(|a| &a.id == aid)
        {
            return Some(found.clone());
        }
        self.attempts.iter().rfind(|a| a.run_id == run.id).cloned()
    }

    pub fn message_text(&self, message_id: &MessageId) -> String {
        self.messages_by_id
            .get(message_id.as_str())
            .map(|message| message.text.clone())
            .unwrap_or_default()
    }

    pub fn checkpoint_by_id(&self, checkpoint_id: &CheckpointId) -> Option<&Checkpoint> {
        self.checkpoints_by_id.get(checkpoint_id.as_str())
    }
}

/// Resolve the git/working directory for a thread from worktree, overrides, or `projection_projects`.
pub(crate) fn resolve_workspace_root(
    conn: &Connection,
    thread: &AppThread,
    overrides: &BTreeMap<String, PathBuf>,
) -> Result<PathBuf, ServerRuntimeError> {
    if let Some(ref wt) = thread.worktree_path {
        let trimmed = wt.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    if let Some(path) = overrides.get(thread.project_id.as_str()) {
        return Ok(path.clone());
    }
    if let Some(record) = find_project_by_id_or_workspace(conn, thread.project_id.as_str())? {
        return Ok(PathBuf::from(record.workspace_root));
    }
    Err(ServerRuntimeError::NotFound(format!(
        "workspace root for project `{}` not found",
        thread.project_id
    )))
}

/// Build a concise single-line thread title from user message text.
pub(crate) fn derive_thread_title(prompt: &str) -> Option<String> {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let truncated: String = collapsed.chars().take(60).collect();
    if collapsed.chars().count() > 60 {
        Some(format!("{truncated}..."))
    } else {
        Some(truncated)
    }
}

/// Format current UTC wall-clock time as ISO-8601 (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
pub fn utc_now_iso() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format_unix_ms_iso(i64::try_from(millis).unwrap_or(i64::MAX))
}

/// Format signed Unix epoch milliseconds as ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
pub fn format_unix_ms_iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let sub_ms = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem_secs = secs.rem_euclid(86_400);
    let hour = rem_secs / 3600;
    let minute = (rem_secs % 3600) / 60;
    let second = rem_secs % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{sub_ms:03}Z")
}

/// Howard Hinnant's civil-from-days conversion from Unix day count (`1970-01-01` = 0).
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year, m, d)
}
