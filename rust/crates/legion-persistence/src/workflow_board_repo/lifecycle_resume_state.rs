use super::super::{WorkflowBoardRepoError, blocker_status::CardBlockerStatus, types::CardRow};
use rusqlite::{Connection, OptionalExtension as _};
use serde_json::Value;
type Result<T> = std::result::Result<T, WorkflowBoardRepoError>;
fn fallback(stage: &str) -> &'static str {
    match stage {
        "spec" => "draft_spec",
        "plan" => "start_plan",
        "ship" => "ready_for_ship",
        _ => "continue_stage",
    }
}
pub(crate) fn canonical_next_action(
    stage: &str,
    status: &str,
    action: Option<&str>,
) -> Option<String> {
    if matches!(stage, "spec" | "plan")
        && matches!(status, "active" | "blocked")
        && action == Some("continue_stage")
    {
        Some(fallback(stage).into())
    } else {
        action.map(str::to_owned)
    }
}
fn appropriate(stage: &str, action: &str) -> bool {
    match stage {
        "spec" => matches!(
            action,
            "draft_spec" | "approve_spec" | "explore_spec" | "author_spec" | "revise_spec"
        ),
        "plan" => matches!(
            action,
            "start_plan" | "author_plan" | "view_plan_thread" | "revise_plan"
        ),
        "execute" => matches!(
            action,
            "start_execute"
                | "continue_execute"
                | "continue_stage"
                | "complete_task"
                | "run_checks_or_next_task"
                | "run_review"
                | "await_review"
                | "revise_execute"
                | "retry_stage"
                | "retry_task"
                | "retry_check"
                | "retry_review"
                | "resolve_contract_violation"
                | "resolve_finding"
                | "reconcile_external_action"
        ),
        "ship" => matches!(action, "ready_for_ship" | "approve_delivery"),
        _ => false,
    }
}
fn pause_context(conn: &Connection, card: &CardRow) -> Result<Option<Value>> {
    let row:Option<(String,String,String)>=conn.query_row("SELECT kind,stage,payload_json FROM workflow_board_revisions WHERE card_id=?1 AND kind IN ('card_paused','card_resumed','exploration_step') ORDER BY revision DESC LIMIT 1",[&card.card_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|source|WorkflowBoardRepoError::Sqlite{operation:"read_pause_resume_context",source})?;
    Ok(row
        .filter(|(kind, stage, _)| kind == "card_paused" && stage == &card.stage)
        .and_then(|(_, _, raw)| serde_json::from_str(&raw).ok()))
}
pub(super) fn resumed_state(
    conn: &Connection,
    card: &CardRow,
    blocker: &CardBlockerStatus,
) -> Result<(&'static str, Option<String>, String)> {
    if blocker.is_blocked {
        return Ok((
            "blocked",
            blocker.blocker_reason.clone(),
            blocker.default_next_action.into(),
        ));
    }
    let context = pause_context(conn, card)?;
    let was_runtime_blocked = context
        .as_ref()
        .and_then(|value| value.get("runtimeBlocked"))
        .and_then(Value::as_bool);
    let preserve_blocked = card.paused_from_status.as_deref() == Some("blocked")
        && match was_runtime_blocked {
            Some(value) => !value,
            None => matches!(card.stage.as_str(), "spec" | "plan"),
        };
    let current = card
        .next_action
        .as_deref()
        .filter(|value| appropriate(&card.stage, value));
    let saved = context
        .as_ref()
        .and_then(|value| value.get("previousNextAction"))
        .and_then(Value::as_str)
        .filter(|value| appropriate(&card.stage, value));
    let action = current
        .or(if was_runtime_blocked == Some(true) {
            None
        } else {
            saved
        })
        .unwrap_or_else(|| {
            if card.next_action.as_deref() == Some("resume_exploration") && card.stage == "spec" {
                "explore_spec"
            } else {
                fallback(&card.stage)
            }
        });
    Ok((
        if preserve_blocked {
            "blocked"
        } else {
            "active"
        },
        if preserve_blocked {
            card.blocker_reason.clone()
        } else {
            None
        },
        action.into(),
    ))
}
