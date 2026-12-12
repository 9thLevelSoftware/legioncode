//! A2A project resolution and thread launch requests.

use legion_contracts::ids::{CommandId, MessageId};
use legion_contracts::orchestration::{
    CreationSource, InitialThreadMessage, ModelSelection, OrchestrationActor,
    ProviderInteractionMode, WorkspaceStrategy,
};
use legion_contracts::policy::RuntimeMode;
use legion_contracts::workbench::AutonomyMode;
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::get_project_mode_state;
use legion_server_runtime::LaunchThreadRequest;
use serde_json::Value;
use uuid::Uuid;

use crate::serve::AppState;

pub(super) fn resolve_a2a_project_and_mode(
    state: &AppState,
    params: &Value,
) -> Result<(String, AutonomyMode), String> {
    let pid = params
        .get("projectId")
        .or_else(|| params.pointer("/metadata/projectId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing `projectId` in A2A task parameters.".to_owned())?;
    let conn = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "Database mutex poisoned.".to_owned())?;
    let proj = find_project_by_id_or_workspace(&*conn, pid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Project `{pid}` was not found."))?;
    let mode = get_project_mode_state(&conn, &proj.id)
        .ok()
        .flatten()
        .map_or(AutonomyMode::Delegate, |s| s.autonomy_mode);
    Ok((proj.id, mode))
}

pub(super) fn build_a2a_launch_request(
    project_id: &str,
    task_id: &str,
    text: String,
) -> Result<LaunchThreadRequest, String> {
    let command_id = CommandId::new(format!("a2a-launch-{}", Uuid::new_v4().simple()))
        .map_err(|e| e.to_string())?;
    let message_id = MessageId::new(format!("a2a-msg-{}", Uuid::new_v4().simple()))
        .map_err(|e| e.to_string())?;
    let instance_id =
        legion_contracts::ids::ProviderInstanceId::new("devReplay").map_err(|e| e.to_string())?;
    Ok(LaunchThreadRequest {
        command_id,
        created_by: OrchestrationActor::Agent,
        creation_source: CreationSource::Mcp,
        thread_id: None,
        stable_launch_key: Some(format!("a2a:{task_id}")),
        reuse_existing_thread: true,
        project_id: project_id.to_owned(),
        title: format!("A2A Task {task_id}"),
        title_renamed: Some(true),
        generate_title: Some(false),
        model_selection: ModelSelection {
            instance_id,
            model: "dev-replay".to_owned(),
            options: None,
        },
        runtime_mode: RuntimeMode::ApprovalRequired,
        interaction_mode: ProviderInteractionMode::Default,
        workspace_strategy: WorkspaceStrategy::Root { branch: None },
        workflow_run: None,
        link_origin: None,
        delegated_from: None,
        initial_message: Some(InitialThreadMessage {
            message_id,
            text,
            attachments: Vec::new(),
            context: None,
            title_seed: None,
            scheduled_task_id: None,
            sender_thread_id: None,
            output_schema: None,
            workspace_strategy: None,
        }),
    })
}
