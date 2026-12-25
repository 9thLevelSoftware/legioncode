//! A feature planned from an ordinary chat, through the server's own message and tool routes.
use super::{managed_codex_plan_draft_tests::prepare_server, *};
use legion_persistence::auth_mutations::IssuedSession;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::{Value, json};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const DISPATCH: &str = "orchestration.dispatchCommand";
const LAUNCH: &str = "orchestration.launchThread";

struct Chat {
    server: RunningServer,
    person: IssuedSession,
    root: tempfile::TempDir,
}
impl Chat {
    /// A chat whose first message is `m1`.
    async fn start(worktree: Option<&str>) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let (server, person) = Box::pin(prepare_server(root.path(), "codex".as_ref())).await?;
        let strategy = match worktree {
            Some(name) => {
                let path = root.path().join(name);
                std::fs::create_dir(&path)?;
                json!({"type": "existing_worktree", "worktreePath": path, "branch": "topic"})
            }
            None => json!({"type": "root"}),
        };
        let chat = Self {
            server,
            person,
            root,
        };
        let launched = chat
            .send_raw(
                LAUNCH,
                json!({
                    "commandId": "launch", "threadId": "chat", "projectId": "project", "title": "Chat",
                    "modelSelection": {"instanceId": "mock-codex", "model": "model"},
                    "runtimeMode": "approval-required", "interactionMode": "default",
                    "workspaceStrategy": strategy,
                    "initialMessage": {"messageId": "m1", "text": "Plan a feature", "attachments": []}
                }),
            )
            .await;
        assert!(
            matches!(launched, RpcExit::Success { .. }),
            "chat did not start: {launched:?}"
        );
        Ok(chat)
    }
    async fn send_raw(&self, tag: &str, payload: Value) -> RpcExit {
        let state = &self.server.test_state;
        rpc::with_chat_sender(
            state,
            &self.person.subject,
            &self.person.session_id,
            tag,
            payload,
            |payload| {
                ws_mcp::dispatch_unary_ws_rpc(
                    state,
                    legion_contracts::permissions::RpcCallerKind::Client,
                    tag,
                    payload,
                )
            },
        )
        .await
    }
    async fn say(&self, message: &str) -> Result {
        self.finish_turn()?;
        let sent = self
            .send_raw(
                DISPATCH,
                json!({
                    "type": "message.dispatch", "commandId": format!("send-{message}"),
                    "createdBy": "user", "creationSource": "web", "threadId": "chat",
                    "messageId": message, "text": "Next", "attachments": [],
                    "dispatchMode": {"type": "start_immediately"}
                }),
            )
            .await;
        assert!(matches!(sent, RpcExit::Success { .. }), "{sent:?}");
        Ok(())
    }
    fn sql<T: rusqlite::types::FromSql>(&self, query: &str) -> Result<T> {
        let conn = self
            .server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        Ok(conn.query_row(query, [], |row| row.get(0))?)
    }
    fn finish_turn(&self) -> Result {
        let conn = self
            .server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        conn.execute_batch(
            "UPDATE orchestration_v2_projection_runs SET status='completed',
               payload_json=json_set(payload_json,'$.status','completed');",
        )?;
        let broker = self.server.managed_test_broker.as_ref().ok_or("broker")?;
        broker.end_turn_for_tests(&conn, "chat")?;
        Ok(())
    }
    fn turn(&self, message: &str) -> Result<Option<String>> {
        let broker = self.server.managed_test_broker.as_ref().ok_or("broker")?;
        let conn = self
            .server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        Ok(broker.turn_bearer_for_tests(&conn, "chat", message)?)
    }
    async fn rpc(&self, bearer: &str, method: &str, params: Value) -> Result<(u16, Value)> {
        let response = reqwest::Client::new()
            .post(format!("http://{}/mcp", self.server.addr()))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(bearer)
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .send()
            .await?;
        let status = response.status().as_u16();
        Ok((status, response.json().await?))
    }
    async fn tools(&self, bearer: &str) -> Result<Vec<String>> {
        let (_, listed) = self.rpc(bearer, "tools/list", json!({})).await?;
        Ok(listed["result"]["tools"]
            .as_array()
            .ok_or("tools")?
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .map(|name| name.trim_start_matches("legion_").to_owned())
            .collect())
    }
    /// The tool's result, or its refusal as an error.
    async fn call(
        &self,
        bearer: &str,
        tool: &str,
        args: Value,
    ) -> Result<std::result::Result<Value, String>> {
        let (status, body) = self
            .rpc(
                bearer,
                "tools/call",
                json!({"name": format!("legion_{tool}"), "arguments": args}),
            )
            .await?;
        if status != 200 {
            return Ok(Err(body.to_string()));
        }
        let result = &body["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        Ok(if result["isError"] == false {
            Ok(result["structuredContent"].clone())
        } else {
            Err(text.to_owned())
        })
    }
    async fn create(&self, bearer: &str) -> Result<std::result::Result<Value, String>> {
        self.call(
            bearer,
            "workflow_board_create_feature",
            json!({"title": "Export", "description": "Export rows as CSV"}),
        )
        .await
    }
    fn board(&self) -> &legion_server_runtime::ProjectWorkflowBoardService {
        self.server
            .managed_test_board
            .as_ref()
            .expect("native board")
    }
    async fn start_stage(&self, card: &Value, revision: u64, stage: &str) -> Result<Value> {
        let broker = self.server.managed_test_broker.as_ref().ok_or("broker")?;
        let started = self
            .board()
            .start_stage_authenticated(
                &serde_json::from_value(
                    json!({"cardId": card, "expectedRevision": revision, "stage": stage}),
                )?,
                &self.person.subject,
                &self.person.session_id,
                broker,
            )
            .await
            .map_err(|error| error.message)?;
        Ok(serde_json::to_value(started)?)
    }
    fn detail(&self, card: &Value) -> Result<Value> {
        let detail = self
            .board()
            .get_card_detail(&serde_json::from_value(json!({"cardId": card}))?)
            .map_err(|error| error.message)?;
        Ok(serde_json::to_value(detail)?)
    }
}

const CHAT_CARDS: &str = "SELECT count(*) FROM workflow_board_cards WHERE card_id<>'card'";

#[tokio::test]
async fn a_chat_turn_can_only_create_its_own_feature() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    let first = chat.turn("m1")?.ok_or("lease")?;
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
    let chat = Box::pin(Chat::start(None)).await?;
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
async fn a_manual_project_refuses_with_a_reason_the_agent_can_repeat() -> Result {
    let chat = Box::pin(Chat::start(None)).await?;
    chat.server.orchestrator.sink().db().lock().map_err(|_| "lock")?.execute(
        "INSERT INTO workbench_project_modes(project_id,autonomy_mode,policy_overrides_json,updated_at)
         VALUES('project','manual','[]','now')",
        [],
    )?;
    let bearer = chat.turn("m1")?.ok_or("lease")?;
    let refused = chat.create(&bearer).await?;
    let refused = refused.expect_err("refused");
    assert!(refused.contains("Autonomy mode `manual`"), "{refused}");
    assert_eq!(chat.sql::<i64>(CHAT_CARDS)?, 0);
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
