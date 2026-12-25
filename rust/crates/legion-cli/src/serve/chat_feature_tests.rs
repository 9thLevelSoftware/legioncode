//! A feature planned from an ordinary chat, through the server's own message and tool routes.
mod failed_stage;
mod support;

use legion_protocol::rpc_codec::RpcExit;
use serde_json::{Value, json};
use support::{Chat, Result};

use super::ws_mcp;

const CHAT_CARDS: &str = "SELECT count(*) FROM workflow_board_cards WHERE card_id<>'card'";

#[tokio::test]
async fn a_chat_turn_can_only_create_its_own_feature() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let first = chat.turn("m1")?.ok_or("lease")?;
    let introduction = chat.introduction(&first).await?;
    assert!(introduction.contains("asks to plan"), "{introduction}");
    assert_eq!(chat.introduction("unknown").await?, "");
    let events = chat.rpc(&first, "events/list", json!({})).await?;
    assert_eq!(events.0, 403);
    for (tool, args) in [
        ("workflow_board_read_brief", json!({"cardId": "card"})),
        (
            "workflow_board_propose",
            json!({"cardId": "card", "stage": "spec", "kind": "spec", "expectedRevision": 1, "brief": "x"}),
        ),
        ("thread_send", json!({"threadId": "thread", "message": "x"})),
        ("workflow", json!({"action": "list"})),
    ] {
        assert!(chat.call(&first, tool, args).await?.is_err(), "{tool}");
    }
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 0);
    chat.server.shutdown().await?;
    Ok(())
}

async fn plan_in_the_same_chat(chat: &Chat, card: &Value) -> Result {
    let revision = chat.detail(card)?["revision"].as_u64().ok_or("revision")?;
    let busy = chat.start_stage(card, revision, "plan").await;
    assert!(
        busy.is_err_and(|error| error.to_string().contains("still working")),
        "a working chat cannot start the plan"
    );
    chat.finish_turn()?;
    let started = chat.start_stage(card, revision, "plan").await?;
    assert_eq!(started["threadId"], "chat");
    let planning = chat.turn("the-started-turn")?.ok_or("plan lease")?;
    let introduction = chat.introduction(&planning).await?;
    assert!(
        introduction.contains("this chat is planning"),
        "{introduction}"
    );
    let plan = json!({"stage": "plan", "kind": "plan", "expectedRevision": started["revision"],
        "tasks": [{"taskId": "T1", "title": "Write the file", "filesAllowed": ["src/export.txt"], "testingMethod": "existing-checks"}]});
    let mut spec = plan.clone();
    spec["stage"] = json!("spec");
    assert!(
        chat.call(&planning, "workflow_board_propose", spec)
            .await?
            .is_err()
    );
    chat.call(&planning, "workflow_board_propose", plan)
        .await??;
    let planned = chat.detail(card)?;
    assert_eq!(planned["plan"]["tasks"][0]["taskId"], "T1");
    assert_eq!(
        planned["planApproval"],
        Value::Null,
        "only a person approves"
    );
    assert_eq!(
        chat.sql::<i64>("SELECT count(*) FROM workflow_board_approvals WHERE gate='plan'")?,
        0
    );
    Ok(())
}

#[tokio::test]
async fn a_feature_is_specced_over_three_messages_and_planned_in_one_chat() -> Result {
    for driver in ["codex", "claudeAgent"] {
        Box::pin(specced_and_planned_on(driver)).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_provider_that_cannot_take_the_tools_creates_no_feature() -> Result {
    let chat = Box::pin(Chat::start_on("cursor", None)).await?;
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let refused = chat.create(&bearer).await?.err().ok_or("a refusal")?;
    assert!(refused.contains("Only a Codex or Claude chat"), "{refused}");
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 0);
    chat.server.shutdown().await?;
    Ok(())
}

async fn specced_and_planned_on(driver: &str) -> Result {
    let chat = Box::pin(Chat::start_on(driver, None)).await?;
    let first = chat.turn("m1")?.ok_or("first turn's lease")?;
    assert_eq!(
        chat.tools(&first).await?,
        [
            "workflow_board_create_feature",
            "workflow_board_read_brief",
            "workflow_board_propose"
        ]
    );
    let created = chat.create(&first).await??;
    let card = created["cardId"].clone();
    assert!(chat.create(&first).await?.is_err(), "one feature per chat");
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 1);
    let detail = chat.detail(&card)?;
    assert_eq!(detail["chatThreadId"], "chat");
    assert_eq!(detail["stageRuns"][0]["threadId"], "chat");
    let brief = chat
        .call(&first, "workflow_board_read_brief", json!({}))
        .await??;
    assert_eq!(brief["cardId"], card);

    let mut revision = brief["revision"].as_u64().ok_or("revision")?;
    for message in ["m1", "m2", "m3"] {
        let bearer = if message == "m1" {
            first.clone()
        } else {
            chat.say(message).await?;
            chat.turn(message)?.ok_or("later turn's lease")?
        };
        if message != "m1" {
            assert!(chat.create(&bearer).await?.is_err());
        }
        let foreign = chat
            .call(
                &bearer,
                "workflow_board_propose",
                json!({"cardId": "card", "stage": "spec", "kind": "spec", "expectedRevision": 1, "brief": "x"}),
            )
            .await?;
        assert!(foreign.is_err(), "another card");
        let saved = chat
            .call(
                &bearer,
                "workflow_board_propose",
                json!({"stage": "spec", "kind": "spec", "expectedRevision": revision,
                    "brief": format!("Export rows, draft {message}"),
                    "acceptanceCriteria": [{"id": "AC-01", "text": "A CSV file is written"}]}),
            )
            .await??;
        revision = saved["revision"].as_u64().ok_or("revision")?;
    }
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 1);

    let shown = chat.detail(&card)?;
    let approve = |revision: u64| json!({"cardId": card, "expectedRevision": revision, "expectedDigest": shown["spec"]["specDigest"]});
    let stale = chat
        .board()
        .approve_spec_authenticated(
            &serde_json::from_value(approve(revision - 1))?,
            &chat.person.subject,
            &chat.person.session_id,
        )
        .await;
    assert!(stale.is_err(), "an older draft cannot be approved");
    chat.board()
        .approve_spec_authenticated(
            &serde_json::from_value(approve(revision))?,
            &chat.person.subject,
            &chat.person.session_id,
        )
        .await
        .map_err(|error| error.message)?;

    plan_in_the_same_chat(&chat, &card).await?;
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn unlinking_keeps_the_card_and_lets_the_chat_start_another() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let first = chat.turn("m1")?.ok_or("lease")?;
    let card = chat.create(&first).await??["cardId"].clone();
    let revision = chat.detail(&card)?["revision"].clone();
    let unlink = |revision: Value| {
        ws_mcp::dispatch_unary_ws_rpc(
            &chat.server.test_state,
            legion_contracts::permissions::RpcCallerKind::Client,
            "workflowBoard.unlinkChat",
            json!({"cardId": card, "expectedRevision": revision}),
        )
    };
    assert!(matches!(unlink(json!(999)).await, RpcExit::Failure { .. }));
    assert!(matches!(unlink(revision).await, RpcExit::Success { .. }));
    let refused = chat
        .call(&first, "workflow_board_read_brief", json!({}))
        .await?;
    assert!(refused.is_err(), "the running turn loses the card");
    let kept = chat.detail(&card)?;
    assert_eq!(kept["title"], "Export");
    assert_eq!(kept.get("chatThreadId"), None);

    chat.say("m2").await?;
    let next = chat.turn("m2")?.ok_or("lease")?;
    chat.create(&next).await??;
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 2);
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn the_card_uses_the_checkout_the_chat_uses() -> Result {
    for worktree in [None, Some("topic-worktree")] {
        let chat = Box::pin(Chat::start(worktree)).await?;
        let repo = chat.root.path().join("repo");
        let bearer = chat.turn("m1")?.ok_or("lease")?;
        let card = chat.create(&bearer).await??["cardId"].clone();
        let home = worktree.map_or(repo.clone(), |name| chat.root.path().join(name));
        let deliverables = home
            .join(".legion/workflows")
            .join(card.as_str().ok_or("card id")?);
        assert!(deliverables.join("spec.md").is_file());
        let entries = std::fs::read_dir(&home)?.count();
        assert_eq!(entries, 1, "only .legion is added");
        if worktree.is_some() {
            assert!(
                !repo.join(".legion").exists(),
                "the main checkout is untouched"
            );
        }
        let made = std::fs::read_dir(&chat.server.paths.worktrees_dir).map_or(0, Iterator::count);
        assert_eq!(made, 0, "no worktree is created");
        chat.server.shutdown().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_manual_or_assist_project_refuses_with_a_reason_the_agent_can_repeat() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    for (message, mode) in [("m1", "manual"), ("m2", "assist")] {
        chat.set_mode(mode)?;
        if message != "m1" {
            chat.say(message).await?;
        }
        let bearer = chat.turn(message)?.ok_or("lease")?;
        let refused = chat.create(&bearer).await?.expect_err(mode);
        assert!(
            refused.contains(&format!("Autonomy mode `{mode}`")),
            "{refused}"
        );
        let elsewhere = json!({"title": "Export", "description": "CSV", "projectId": "other"});
        let refused = chat
            .call(&bearer, "workflow_board_create_feature", elsewhere)
            .await?;
        let refused = refused.expect_err("naming another project must not avoid the refusal");
        assert!(refused.contains("Autonomy mode"), "{refused}");
    }
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 0);
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn a_draft_stops_when_the_project_leaves_delegate_mid_turn() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let revision = chat.create(&bearer).await??["revision"].clone();
    chat.set_mode("assist")?;
    for project in ["project", "other"] {
        let draft = json!({"projectId": project, "stage": "spec", "kind": "spec",
            "expectedRevision": revision, "brief": "x"});
        let refused = chat.call(&bearer, "workflow_board_propose", draft).await?;
        assert!(
            refused.is_err_and(|error| error.contains("Autonomy mode")),
            "{project}"
        );
    }
    chat.server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn turning_workflows_off_leaves_an_ordinary_chat() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let running = chat.turn("m1")?.ok_or("lease")?;
    let manager = chat
        .server
        .test_state
        .runtime_http
        .workflow_manager
        .as_ref()
        .ok_or("workflow manager")?;
    manager.set_enabled(false);
    let refused = chat.create(&running).await?;
    assert!(refused.is_err_and(|error| error.contains("Workflows are off")));
    chat.say("m2").await?;
    assert_eq!(chat.turn("m2")?, None);
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 0);
    chat.server.shutdown().await?;
    Ok(())
}
