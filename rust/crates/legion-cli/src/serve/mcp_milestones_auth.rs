//! MCP caller authentication and managed thread scopes.

use axum::http::HeaderMap;
use legion_persistence::pairing_tokens::verify_bearer_session_with_conn;
use legion_protocol::mcp::matches_mcp_header;
use std::time::{SystemTime, UNIX_EPOCH};

use super::McpCallerContext;
use crate::serve::AppState;

pub(in crate::serve) fn authorize_caller(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<McpCallerContext> {
    let thread_id = headers
        .iter()
        .find(|(name, _)| matches_mcp_header(name.as_str(), "thread-id"))
        .and_then(|(_, val)| val.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let bearer = bearer_token(headers);
    if let Some(token) =
        bearer.filter(|token| legion_server_runtime::NativeStageDraftMcp::is_draft_bearer(token))
    {
        let thread = thread_id.as_deref();
        return crate::serve::mcp_stage_draft::authenticate(state, token, thread)
            .or_else(|| crate::serve::mcp_chat_feature::authenticate(state, token, thread));
    }
    if let Some(bearer) =
        bearer.filter(|token| legion_server_runtime::ManagedSpecMcp::is_managed_bearer(token))
    {
        let broker = state.managed_spec_mcp.as_ref()?;
        let conn = state.orchestrator.sink().db().lock().ok()?;
        let identity = broker.authenticate(&conn, bearer).ok().flatten()?;
        if thread_id
            .as_deref()
            .is_some_and(|requested| requested != identity.thread_id)
        {
            return None;
        }
        return Some(McpCallerContext {
            session_id: Some(identity.session_id),
            subject: Some(identity.subject),
            thread_id: Some(identity.thread_id),
            has_thread_scope: true,
            managed_stage_run_id: Some(identity.stage_run_id),
            draft_authority: None,
            chat_authority: None,
        });
    }

    if !state.runtime_http.require_auth {
        return Some(McpCallerContext {
            session_id: None,
            subject: None,
            has_thread_scope: thread_id.is_some(),
            thread_id,
            managed_stage_run_id: None,
            draft_authority: None,
            chat_authority: None,
        });
    }

    let token = bearer?;

    if let Some(ref dev_tok) = state.runtime_http.dev_auth_token
        && dev_tok == token
    {
        return Some(McpCallerContext {
            session_id: None,
            subject: None,
            has_thread_scope: thread_id.is_some(),
            thread_id,
            managed_stage_run_id: None,
            draft_authority: None,
            chat_authority: None,
        });
    }

    let now_ms = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX);
    let session = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .ok()
        .and_then(|conn| verify_bearer_session_with_conn(&conn, token, now_ms).ok())?;
    let subject_thread_id = session
        .subject
        .strip_prefix("thread:")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let (Some(sub_tid), Some(hdr_tid)) = (&subject_thread_id, &thread_id)
        && sub_tid != hdr_tid
    {
        return None;
    }
    let effective_thread_id = subject_thread_id.or(thread_id);
    let has_thread_scope = effective_thread_id.is_some();
    Some(McpCallerContext {
        session_id: Some(session.session_id),
        subject: Some(session.subject),
        thread_id: effective_thread_id,
        has_thread_scope,
        managed_stage_run_id: None,
        draft_authority: None,
        chat_authority: None,
    })
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, rest) = raw.split_once(char::is_whitespace)?;
    let rest = rest.trim();
    (scheme.trim().eq_ignore_ascii_case("Bearer") && !rest.is_empty()).then_some(rest)
}
