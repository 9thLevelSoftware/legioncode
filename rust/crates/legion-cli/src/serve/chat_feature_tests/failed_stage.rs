//! A Spec or Plan turn that ends without a draft leaves a person something to do.
use super::support::{Chat, Result};
use serde_json::{Value, json};

/// What Codex said when the account ran out, word for word.
const LIMIT: &str = "You’ve hit your usage limit. Visit https://chatgpt.com/settings/usage to purchase more credits or try again at Dec 28th, 2026 4:31 PM.";

async fn approved_spec(chat: &Chat) -> Result<Value> {
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let created = chat.create(&bearer).await??;
    let card = created["cardId"].clone();
    let saved = chat
        .call(
            &bearer,
            "workflow_board_propose",
            json!({"stage": "spec", "kind": "spec", "expectedRevision": created["revision"],
                "brief": "Export rows",
                "acceptanceCriteria": [{"id": "AC-01", "text": "A CSV file is written"}]}),
        )
        .await??;
    chat.end_turn("completed", None)?;
    chat.board()
        .approve_spec_authenticated(
            &serde_json::from_value(json!({
                "cardId": card, "expectedRevision": saved["revision"],
                "expectedDigest": chat.detail(&card)?["spec"]["specDigest"]
            }))?,
            &chat.person.subject,
            &chat.person.session_id,
        )
        .await
        .map_err(|error| error.message)?;
    Ok(card)
}

fn runs(chat: &Chat, card: &Value, stage: &str) -> Result<Vec<(Value, Value, bool)>> {
    let detail = chat.detail(card)?;
    Ok(detail["stageRuns"]
        .as_array()
        .ok_or("stage runs")?
        .iter()
        .filter(|run| run["stage"] == stage)
        .map(|run| {
            (
                run["status"].clone(),
                run["lastError"].clone(),
                run["endedAt"].is_string(),
            )
        })
        .collect())
}

async fn try_again(chat: &Chat, card: &Value, stage: &str) -> Result<Value> {
    let revision = chat.detail(card)?["revision"].as_u64().ok_or("revision")?;
    chat.start_stage(card, revision, stage).await
}

#[tokio::test]
async fn a_failed_plan_says_why_and_a_person_can_try_again() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let card = approved_spec(&chat).await?;
    try_again(&chat, &card, "plan").await?;
    // The turn before this stage must not decide how this stage ended.
    chat.board().process_settled_turns().await;
    let waiting = (json!("running"), Value::Null, false);
    assert_eq!(runs(&chat, &card, "plan")?, std::slice::from_ref(&waiting));

    chat.end_turn("failed", Some(LIMIT))?;
    chat.board().process_settled_turns().await;
    let failed = (json!("failed"), json!(LIMIT), true);
    assert_eq!(runs(&chat, &card, "plan")?, std::slice::from_ref(&failed));
    assert_eq!(
        chat.sql::<i64>("SELECT count(*) FROM orchestration_v2_projection_runs")?,
        2,
        "nothing starts again by itself"
    );

    let again = try_again(&chat, &card, "plan").await?;
    assert_eq!(again["threadId"], "chat");
    chat.board().process_settled_turns().await;
    assert_eq!(runs(&chat, &card, "plan")?, [failed, waiting]);
    let bearer = chat.turn("the-started-turn")?.ok_or("plan lease")?;
    chat.call(
        &bearer,
        "workflow_board_propose",
        json!({"stage": "plan", "kind": "plan", "expectedRevision": again["revision"],
            "tasks": [{"taskId": "T1", "title": "Write the file", "filesAllowed": ["src/export.txt"], "testingMethod": "existing-checks"}]}),
    )
    .await??;
    assert_eq!(
        chat.sql::<i64>("SELECT count(*) FROM workflow_board_cards WHERE card_id<>'card'")?,
        1
    );
    assert_eq!(chat.detail(&card)?["planApproval"], Value::Null);
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn a_failed_spec_can_be_tried_again_in_the_same_chat() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let card = chat.create(&bearer).await??["cardId"].clone();
    chat.end_turn("failed", None)?;
    chat.board().process_settled_turns().await;
    assert_eq!(
        runs(&chat, &card, "spec")?,
        [(json!("failed"), Value::Null, true)]
    );
    assert_eq!(try_again(&chat, &card, "spec").await?["threadId"], "chat");
    assert!(chat.turn("the-started-turn")?.is_some());
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn a_turn_that_only_asked_questions_keeps_the_stage_open() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let card = chat.create(&bearer).await??["cardId"].clone();
    chat.end_turn("completed", None)?;
    chat.board().process_settled_turns().await;
    let open = (json!("running"), Value::Null, false);
    assert_eq!(runs(&chat, &card, "spec")?, std::slice::from_ref(&open));
    chat.say("m2").await?;
    assert!(
        chat.turn("m2")?.is_some(),
        "an answer can still save a draft"
    );
    chat.end_turn("completed", None)?;
    try_again(&chat, &card, "spec").await?;
    assert_eq!(runs(&chat, &card, "spec")?, [open]);
    assert!(chat.turn("the-started-turn")?.is_some());
    chat.server.shutdown().await?;
    Ok(())
}
