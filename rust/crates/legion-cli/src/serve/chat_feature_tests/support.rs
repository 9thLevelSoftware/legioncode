//! A chat on a real loopback server, driven the way a signed-in person and their agent do.
use crate::serve::{RunningServer, managed_codex_plan_draft_tests::prepare_server, rpc, ws_mcp};
use legion_persistence::auth_mutations::IssuedSession;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::{Value, json};
pub(super) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const DISPATCH: &str = "orchestration.dispatchCommand";
const LAUNCH: &str = "orchestration.launchThread";

/// An agent CLI that exits at once, so these tests need none installed on the machine.
fn stub_agent(root: &std::path::Path) -> Result<std::path::PathBuf> {
    let (name, script) = if cfg!(windows) {
        ("stub-agent.cmd", "@exit /b 1\r\n")
    } else {
        ("stub-agent", "#!/bin/sh\nexit 1\n")
    };
    let path = root.join(name);
    std::fs::write(&path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(path)
}

pub(super) struct Chat {
    pub(super) server: RunningServer,
    pub(super) person: IssuedSession,
    pub(super) root: tempfile::TempDir,
}
impl Chat {
    /// A chat whose first message is `m1`.
    pub(super) async fn start(worktree: Option<&str>) -> Result<Self> {
        Self::start_on("codex", worktree).await
    }
    pub(super) async fn start_on(driver: &str, worktree: Option<&str>) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let agent = stub_agent(root.path())?;
        let (server, person) =
            Box::pin(prepare_server(root.path(), driver, agent.as_os_str())).await?;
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
    pub(super) async fn send_raw(&self, tag: &str, payload: Value) -> RpcExit {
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
    pub(super) async fn say(&self, message: &str) -> Result {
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
    pub(super) fn sql<T: rusqlite::types::FromSql>(&self, query: &str) -> Result<T> {
        let conn = self
            .server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        Ok(conn.query_row(query, [], |row| row.get(0))?)
    }
    pub(super) fn set_mode(&self, mode: &str) -> Result {
        let sink = self.server.orchestrator.sink();
        sink.db().lock().map_err(|_| "database lock")?.execute(
            "INSERT OR REPLACE INTO workbench_project_modes(project_id,autonomy_mode,policy_overrides_json,updated_at)
             VALUES('project',?1,'[]','now')",
            [mode],
        )?;
        Ok(())
    }
    pub(super) fn finish_turn(&self) -> Result {
        self.end_turn("completed", None)
    }
    /// Ends the running turn the way the runtime records it, with the provider's error if any.
    pub(super) fn end_turn(&self, status: &str, error: Option<&str>) -> Result {
        let conn = self
            .server
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| "database lock")?;
        let now = legion_server_runtime::utc_now_iso();
        if let Some(message) = error {
            conn.execute(
                "INSERT INTO orchestration_v2_projection_turn_items (
                   turn_item_id, thread_id, run_id, ordinal, type, status, updated_at,
                   payload_json, inline_work_output)
                 SELECT 'item-error-' || run_id, thread_id, run_id, 1000 + ordinal, 'error',
                   'failed', ?1, json_object('type', 'error', 'failure', json_object('message', ?2)), 0
                 FROM orchestration_v2_projection_runs
                 WHERE status NOT IN ('completed', 'failed')",
                [&now, message],
            )?;
        }
        conn.execute(
            "UPDATE orchestration_v2_projection_runs SET status=?1, completed_at=?2,
               payload_json=json_set(payload_json,'$.status',?1,'$.completedAt',?2)
             WHERE status NOT IN ('completed', 'failed')",
            [status, &now],
        )?;
        let broker = self.server.managed_test_broker.as_ref().ok_or("broker")?;
        broker.end_turn_for_tests(&conn, "chat")?;
        Ok(())
    }
    pub(super) fn turn(&self, message: &str) -> Result<Option<String>> {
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
    pub(super) async fn rpc(
        &self,
        bearer: &str,
        method: &str,
        params: Value,
    ) -> Result<(u16, Value)> {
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
    /// What the agent CLI shows the model before it looks inside the server.
    pub(super) async fn introduction(&self, bearer: &str) -> Result<String> {
        let (_, hello) = self.rpc(bearer, "initialize", json!({})).await?;
        let text = &hello["result"]["instructions"];
        Ok(text.as_str().unwrap_or_default().to_owned())
    }
    pub(super) async fn tools(&self, bearer: &str) -> Result<Vec<String>> {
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
    pub(super) async fn call(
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
    pub(super) async fn create(&self, bearer: &str) -> Result<std::result::Result<Value, String>> {
        self.call(
            bearer,
            "workflow_board_create_feature",
            json!({"title": "Export", "description": "Export rows as CSV"}),
        )
        .await
    }
    pub(super) fn board(&self) -> &legion_server_runtime::ProjectWorkflowBoardService {
        self.server
            .managed_test_board
            .as_ref()
            .expect("native board")
    }
    pub(super) async fn start_stage(
        &self,
        card: &Value,
        revision: u64,
        stage: &str,
    ) -> Result<Value> {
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
    pub(super) fn detail(&self, card: &Value) -> Result<Value> {
        let detail = self
            .board()
            .get_card_detail(&serde_json::from_value(json!({"cardId": card}))?)
            .map_err(|error| error.message)?;
        Ok(serde_json::to_value(detail)?)
    }
}
