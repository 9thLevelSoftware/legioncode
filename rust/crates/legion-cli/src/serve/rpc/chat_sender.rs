//! Remembers who sent a chat message, so only the turn it starts can create a feature.
use std::future::Future;

use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

use super::AppState;

/// Runs `dispatch` with the message's sender on record, and drops the record if it is refused.
/// A message that cannot be recorded is still sent; its turn just has no feature tools.
pub(in crate::serve) async fn with_chat_sender<F: Future<Output = RpcExit>>(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
    dispatch: impl FnOnce(Value) -> F,
) -> RpcExit {
    let noted = sent_message(tag, &payload)
        .filter(|(thread, message)| note(state, actor, session, thread.as_deref(), message))
        .map(|(_, message)| message);
    let exit = dispatch(payload).await;
    if matches!(exit, RpcExit::Failure { .. })
        && let (Some(message), Some(broker)) = (noted, state.managed_spec_mcp.as_ref())
    {
        broker.chat_messages().forget_chat_message(&message);
    }
    exit
}

fn note(state: &AppState, actor: &str, session: &str, thread: Option<&str>, message: &str) -> bool {
    let (Some(broker), Some(board)) = (
        state.managed_spec_mcp.as_ref(),
        state.runtime_http.workflow_board.as_ref(),
    ) else {
        return false;
    };
    if !board.chat_features_enabled() {
        return false;
    }
    let Ok(conn) = state.orchestrator.sink().db().lock() else {
        return false;
    };
    broker
        .chat_messages()
        .note_chat_message(&conn, thread, message, actor, session)
        .is_ok()
}

/// The thread and message of a message a person typed, and nothing for any other command.
fn sent_message(tag: &str, payload: &Value) -> Option<(Option<String>, String)> {
    let text = |value: &Value, key: &str| value.get(key)?.as_str().map(str::to_owned);
    if tag.ends_with("launchThread") {
        let message = text(payload.get("initialMessage")?, "messageId")?;
        return Some((text(payload, "threadId"), message));
    }
    let machine_sent = [
        "scheduledTaskId",
        "senderThreadId",
        "linkedSender",
        "guestMessageId",
        "notification",
        "delegatedCompletion",
        "idleCompaction",
    ]
    .iter()
    .any(|key| payload.get(*key).is_some_and(|value| !value.is_null()));
    if machine_sent
        || payload.get("type")?.as_str()? != "message.dispatch"
        || payload.get("createdBy")?.as_str()? != "user"
    {
        return None;
    }
    Some((
        Some(text(payload, "threadId")?),
        text(payload, "messageId")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::sent_message;
    use serde_json::json;

    #[test]
    fn only_messages_a_person_typed_are_recorded() {
        let typed = json!({"type": "message.dispatch", "createdBy": "user", "threadId": "t", "messageId": "m"});
        let dispatch = "orchestration.dispatchCommand";
        assert_eq!(
            sent_message(dispatch, &typed),
            Some((Some("t".into()), "m".into()))
        );
        for (key, value) in [
            ("createdBy", json!("agent")),
            ("createdBy", json!("system")),
            ("scheduledTaskId", json!("task")),
            ("senderThreadId", json!("other")),
            ("guestMessageId", json!("guest")),
            ("delegatedCompletion", json!({})),
            ("type", json!("thread.stop")),
        ] {
            let mut sent = typed.clone();
            sent[key] = value;
            assert_eq!(sent_message(dispatch, &sent), None, "{key}");
        }
        let launch = "orchestration.launchThread";
        assert_eq!(
            sent_message(launch, &json!({"initialMessage": {"messageId": "m"}})),
            Some((None, "m".into()))
        );
        assert_eq!(sent_message(launch, &json!({"threadId": "t"})), None);
    }
}
