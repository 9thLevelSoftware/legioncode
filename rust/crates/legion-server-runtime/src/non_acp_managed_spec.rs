//! A managed credential is process-local and retired before another turn can reuse its context.
use crate::{
    ManagedSpecMcp,
    error::ServerRuntimeError,
    managed_spec_mcp::ManagedSpecMcpLease,
    non_acp_subprocess::{
        NonAcpProcessRegistry, NonAcpSubprocessInput, execute_non_acp_subprocess_turn,
        execute_scoped_non_acp_turn,
    },
    non_acp_subprocess_proto::NonAcpSubprocessKind,
};
use legion_orchestrator::sink::EventSink;
use legion_providers::drivers::{ProviderLaunchSpec, codex_thread_runtime_config_overrides};
use serde_json::json;

/// Loopback answers at once, so an ordinary chat gives up quickly and answers without the tools.
const CHAT_CONNECT_SECONDS: u64 = 2;

/// Fixed, so a resumed chat sees the same tool names; short, because Claude caps a name at 64.
const CLAUDE_SERVER: &str = "legion-planning";

struct Retirement<'a> {
    sink: &'a EventSink,
    broker: &'a ManagedSpecMcp,
    lease: ManagedSpecMcpLease,
    retired: bool,
}
impl Retirement<'_> {
    fn retire(&mut self) -> Result<(), ServerRuntimeError> {
        let conn = self.sink.db().lock().map_err(|_| {
            ServerRuntimeError::Persistence("Managed planning database lock unavailable".into())
        })?;
        self.broker.retire(&conn, &self.lease).map_err(|_| {
            ServerRuntimeError::Persistence("Managed planning credential retirement failed".into())
        })?;
        self.retired = true;
        Ok(())
    }
}
impl Drop for Retirement<'_> {
    fn drop(&mut self) {
        if !self.retired {
            let _ = self.retire();
        }
    }
}

pub(crate) async fn execute(
    orchestrator: &legion_orchestrator::Orchestrator,
    registry: &NonAcpProcessRegistry,
    launch: &ProviderLaunchSpec,
    input: &NonAcpSubprocessInput,
    broker: Option<&ManagedSpecMcp>,
) -> Result<(), ServerRuntimeError> {
    let sink = orchestrator.sink();
    let Some(broker) = broker else {
        return execute_non_acp_subprocess_turn(sink, registry, launch, input).await;
    };
    let (lease, stage_thread) = {
        let binding = crate::workflow_board_spec_readiness::await_binding(
            orchestrator,
            input.run.thread_id.as_str(),
        )
        .await?;
        let stage_thread = binding.is_some();
        let conn = sink.db().lock().map_err(|_| {
            ServerRuntimeError::Persistence("Managed planning database lock unavailable".into())
        })?;
        let lease = broker.lease_for_turn(
            &conn,
            input.run.thread_id.as_str(),
            input.run.user_message_id.as_str(),
        );
        let lease = match lease {
            Ok(lease) => lease,
            // An ordinary chat still answers when its feature tools are unavailable.
            Err(_) if !stage_thread => None,
            Err(_) => {
                return Err(ServerRuntimeError::Persistence(
                    "Managed planning authorization unavailable".into(),
                ));
            }
        };
        (lease, stage_thread)
    };
    let Some(lease) = lease else {
        return execute_non_acp_subprocess_turn(sink, registry, launch, input).await;
    };
    let mut retirement = Retirement {
        sink,
        broker,
        lease,
        retired: false,
    };
    let scoped = scope_launch(
        input.kind,
        launch,
        input.run.thread_id.as_str(),
        &retirement.lease,
        stage_thread,
    )?;
    let result =
        execute_scoped_non_acp_turn(sink, registry, &scoped, input, Some(&retirement.lease)).await;
    let retired = retirement.retire();
    // The grant is already gone from memory, so an ordinary chat keeps its finished reply.
    if stage_thread {
        retired?;
    }
    result.map_err(|error| ServerRuntimeError::Process(retirement.lease.redact(&error.to_string())))
}
fn scope_launch(
    kind: NonAcpSubprocessKind,
    base: &ProviderLaunchSpec,
    thread: &str,
    lease: &ManagedSpecMcpLease,
    required: bool,
) -> Result<ProviderLaunchSpec, ServerRuntimeError> {
    let mut launch = base.clone();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let env_name = format!("LEGIONCODE_MANAGED_SPEC_MCP_{nonce}");
    let (endpoint, bearer) = lease.credentials();
    launch.env.insert(env_name.clone(), bearer.to_owned());
    if kind == NonAcpSubprocessKind::ClaudeStreamJson {
        // Claude Code replaces `${NAME}` itself, so only its environment holds the bearer.
        let config = json!({ "mcpServers": { CLAUDE_SERVER: {
            "type": "http",
            "url": endpoint,
            "headers": { "Authorization": format!("Bearer ${{{env_name}}}") },
            // Claude otherwise lists only tool names, and plans in prose without looking inside.
            "alwaysLoad": true
        }}});
        launch.args.extend([
            "--mcp-config".to_owned(),
            config.to_string(),
            "--allowedTools".to_owned(),
            format!("mcp__{CLAUDE_SERVER}"),
        ]);
        return Ok(launch);
    }
    let server = format!("legion-managed-spec-{nonce}");
    let mut overrides = codex_thread_runtime_config_overrides(Some(thread), &[], None);
    overrides.insert(format!("mcp_servers.{server}.url"), json!(endpoint));
    overrides.insert(
        format!("mcp_servers.{server}.bearer_token_env_var"),
        json!(env_name),
    );
    overrides.insert(format!("mcp_servers.{server}.enabled"), json!(true));
    overrides.insert(format!("mcp_servers.{server}.required"), json!(required));
    if !required {
        overrides.insert(
            format!("mcp_servers.{server}.startup_timeout_sec"),
            json!(CHAT_CONNECT_SECONDS),
        );
    }
    for (key, value) in overrides {
        launch.args.push("-c".into());
        launch.args.push(format!(
            "{key}={}",
            serde_json::to_string(&value).map_err(|_| ServerRuntimeError::Process(
                "Managed planning configuration encoding failed".into()
            ))?
        ));
    }
    Ok(launch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed_spec_mcp::ManagedSpecMcpIdentity;

    #[test]
    fn only_a_stage_thread_requires_its_tools_and_the_bearer_stays_off_the_command_line()
    -> Result<(), ServerRuntimeError> {
        let base = ProviderLaunchSpec {
            executable: "codex".into(),
            args: vec!["app-server".into()],
            env: std::collections::BTreeMap::new(),
            removed_env_keys: Vec::new(),
            cwd: None,
            cancel_behavior: "interrupt",
        };
        let lease = ManagedSpecMcpLease {
            endpoint: "http://127.0.0.1:1/mcp".into(),
            bearer: "secret-bearer".into(),
            bearer_hash: [0; 32],
            identity: ManagedSpecMcpIdentity {
                session_id: "session".into(),
                subject: "subject".into(),
                stage_run_id: String::new(),
                thread_id: "chat".into(),
            },
            expires_at_ms: i64::MAX,
        };
        for stage_thread in [false, true] {
            let launch = scope_launch(
                NonAcpSubprocessKind::CodexAppServer,
                &base,
                "chat",
                &lease,
                stage_thread,
            )?;
            let has = |suffix: &str| launch.args.iter().any(|arg| arg.ends_with(suffix));
            assert!(has(&format!(".required={stage_thread}")));
            assert_eq!(has(".startup_timeout_sec=2"), !stage_thread);
            assert!(!launch.args.join(" ").contains("secret-bearer"));
        }
        Ok(())
    }
}
