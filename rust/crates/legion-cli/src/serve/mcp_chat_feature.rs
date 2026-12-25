//! The one board tool an ordinary chat turn gets: create this chat's feature card.
use std::sync::Arc;

use legion_contracts::workflow_board::WorkflowBoardStageDraftStage as Stage;
use legion_server_runtime::ChatFeatureAuthority;
use serde_json::{Value, json};

use super::AppState;
use super::mcp_milestones::McpCallerContext;

const CREATE: &str = "workflow_board_create_feature";
const TITLE_LIMIT: usize = 200;
const DESCRIPTION_LIMIT: usize = 8_000;

/// Codex reads the tool list once per turn, so the Spec tools are listed before the card exists.
pub(super) fn tools(name: &dyn Fn(&str) -> String) -> Vec<Value> {
    let mut tools = vec![json!({
        "name": name(CREATE),
        "description": "Create a feature card on the Workflow Board for this chat. Use it only when the user asks to plan, spec or design a feature, or asks for a feature card. Do not use it for questions, explanations, reviews, or a change the user wants made now; answer those as usual. After it succeeds, read the brief, ask the user anything you need to know in this chat, and propose the Spec with acceptance criteria. Do not start implementing. The user reviews and approves in the feature panel; you cannot approve.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "title": { "type": "string", "maxLength": TITLE_LIMIT, "description": "Short name for the feature." },
                "description": { "type": "string", "maxLength": DESCRIPTION_LIMIT, "description": "What the user asked for, in their terms." }
            },
            "required": ["title", "description"],
            "additionalProperties": false
        }
    })];
    tools.extend(super::mcp_stage_draft::tools(name, Stage::Spec));
    tools
}

pub(super) fn authenticate(
    state: &AppState,
    token: &str,
    thread: Option<&str>,
) -> Option<McpCallerContext> {
    let broker = state.managed_spec_mcp.as_ref()?;
    let conn = state.orchestrator.sink().db().lock().ok()?;
    let authority = broker.chat_authority(&conn, token).ok().flatten()?;
    if thread.is_some_and(|thread| thread != authority.thread_id()) {
        return None;
    }
    Some(McpCallerContext {
        session_id: None,
        subject: Some(authority.subject()),
        thread_id: Some(authority.thread_id().into()),
        has_thread_scope: true,
        managed_stage_run_id: None,
        draft_authority: None,
        chat_authority: Some(authority),
    })
}

/// Handles every call from a chat that has no feature yet. Only creation is allowed.
pub(super) async fn call(
    state: &Arc<AppState>,
    authority: &ChatFeatureAuthority,
    canonical: &str,
    args: &Value,
) -> Result<Value, String> {
    if canonical != CREATE {
        return Err(
            "This chat has no feature yet. Create one first, and only if the user asked to plan a feature."
                .to_owned(),
        );
    }
    let title = text(args, "title", TITLE_LIMIT)?;
    let description = text(args, "description", DESCRIPTION_LIMIT)?;
    let (Some(board), Some(broker)) = (
        state.runtime_http.workflow_board.as_ref(),
        state.managed_spec_mcp.as_deref(),
    ) else {
        return Err("Workflow board service is unavailable.".to_owned());
    };
    let created = board.create_feature_from_chat(broker, authority, title, description);
    let detail = Box::pin(created).await.map_err(|error| error.message)?;
    Ok(json!({
        "cardId": detail.summary.card_id,
        "revision": detail.summary.revision,
        "stage": "spec",
        "next": "Read the brief, ask the user in this chat about anything unclear, then propose the Spec with acceptance criteria. The user approves it in the feature panel.",
    }))
}

fn text<'a>(args: &'a Value, key: &str, limit: usize) -> Result<&'a str, String> {
    let value = args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing required `{key}` parameter."))?;
    if value.chars().count() > limit {
        return Err(format!("`{key}` must be at most {limit} characters."));
    }
    Ok(value)
}
