//! Live `Orchestrator` and `WorkflowEngine` implementation of [`super::a2a_adapter::A2aTaskBackend`].

#[path = "a2a_backend_launch.rs"]
mod launch;
use launch::{build_a2a_launch_request, resolve_a2a_project_and_mode};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{CommandId, ThreadId};
use legion_contracts::orchestration::{OrchestrationCommand, ThreadStopCommand};
use legion_contracts::workbench::AutonomyMode;
use legion_server_runtime::{ThreadLauncher, utc_now_iso};
use legion_workflows::types::{WorkflowStepKind, WorkflowStepStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use super::AppState;
use super::a2a_adapter::{
    A2aBoxFuture, A2aTask, A2aTaskBackend, A2aTaskState, A2aTaskStatus, extract_prompt_text,
};

#[derive(Debug, Clone)]
pub(super) enum MappedTarget {
    Workflow {
        run_id: String,
        project_id: String,
        autonomy_mode: AutonomyMode,
    },
    Thread {
        thread_id: String,
        project_id: String,
        autonomy_mode: AutonomyMode,
    },
}

/// In-memory task ID -> `Orchestrator` / `WorkflowEngine` target registry.
#[derive(Default)]
pub(crate) struct LiveA2aRegistry {
    pub(super) tasks: Mutex<HashMap<String, MappedTarget>>,
}

pub(super) struct AppA2aBackend<'a> {
    pub(super) state: &'a Arc<AppState>,
}

impl A2aTaskBackend for AppA2aBackend<'_> {
    fn submit_task<'a>(&'a self, params: &'a Value) -> A2aBoxFuture<'a, Result<A2aTask, String>> {
        Box::pin(async move {
            let task_id = params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("a2a-{}", Uuid::new_v4().simple()), str::to_owned);
            let prompt = extract_prompt_text(params)?;
            let (project_id, mode) = resolve_a2a_project_and_mode(self.state, params)?;
            if mode == AutonomyMode::Manual {
                return Err(
                    "Project autonomy mode is `manual`; autonomous A2A task submission is blocked."
                        .to_owned(),
                );
            }

            if let Some(wf_name) = params
                .get("workflowName")
                .or_else(|| params.pointer("/metadata/workflowName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let engine = self
                    .state
                    .runtime_http
                    .workflow_engine()
                    .ok_or_else(|| "Workflow engine is unavailable.".to_owned())?;
                let run_id = engine
                    .start(
                        wf_name,
                        json!({
                            "prompt": prompt,
                            "projectId": project_id,
                            "a2aTaskId": task_id,
                            "controlContract": params.get("controlContract").cloned().unwrap_or(Value::Null),
                        }),
                        &format!("a2a:{task_id}"),
                        None,
                        None,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                if let Ok(mut map) = self.state.a2a_registry.tasks.lock() {
                    map.insert(
                        task_id.clone(),
                        MappedTarget::Workflow {
                            run_id,
                            project_id,
                            autonomy_mode: mode,
                        },
                    );
                }
                return self.get_task(&task_id).await;
            }

            let launcher = ThreadLauncher::new(
                Arc::clone(&self.state.orchestrator),
                self.state.paths.worktrees_dir.clone(),
            )
            .with_settings_path(Some(self.state.paths.settings_path.clone()));
            let launch_res = launcher
                .launch_thread(build_a2a_launch_request(&project_id, &task_id, prompt)?)
                .await
                .map_err(|e| e.to_string())?;
            if let Ok(mut map) = self.state.a2a_registry.tasks.lock() {
                map.insert(
                    task_id.clone(),
                    MappedTarget::Thread {
                        thread_id: launch_res.thread_id.as_str().to_owned(),
                        project_id,
                        autonomy_mode: mode,
                    },
                );
            }
            self.get_task(&task_id).await
        })
    }

    fn get_task<'a>(&'a self, task_id: &'a str) -> A2aBoxFuture<'a, Result<A2aTask, String>> {
        Box::pin(async move {
            match lookup_task(self.state, task_id)? {
                MappedTarget::Workflow {
                    run_id,
                    project_id,
                    autonomy_mode,
                } => {
                    inspect_workflow_task(self.state, task_id, &run_id, &project_id, autonomy_mode)
                }
                MappedTarget::Thread {
                    thread_id,
                    project_id,
                    autonomy_mode,
                } => {
                    inspect_thread_task(self.state, task_id, &thread_id, &project_id, autonomy_mode)
                }
            }
        })
    }

    fn cancel_task<'a>(
        &'a self,
        task_id: &'a str,
        reason: Option<String>,
    ) -> A2aBoxFuture<'a, Result<A2aTask, String>> {
        Box::pin(async move {
            match lookup_task(self.state, task_id)? {
                MappedTarget::Workflow {
                    ref run_id,
                    ref project_id,
                    autonomy_mode,
                } => {
                    if let Some(engine) = self.state.runtime_http.workflow_engine() {
                        engine
                            .cancel(run_id, reason.clone())
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(build_task_dto(
                        task_id,
                        Some(run_id.clone()),
                        A2aTaskState::Canceled,
                        reason,
                        project_id,
                        autonomy_mode,
                        "workflow",
                    ))
                }
                MappedTarget::Thread {
                    ref thread_id,
                    ref project_id,
                    autonomy_mode,
                } => {
                    let cmd = OrchestrationCommand::ThreadStop(ThreadStopCommand {
                        command_id: CommandId::new(format!("a2a-stop-{}", Uuid::new_v4().simple()))
                            .map_err(|e| e.to_string())?,
                        thread_id: ThreadId::new(thread_id).map_err(|e| e.to_string())?,
                        reason: reason.clone(),
                        stop_delegated_tasks: Some(true),
                    });
                    let _ = self.state.orchestrator.dispatch_now(&cmd).await;
                    Ok(build_task_dto(
                        task_id,
                        Some(thread_id.clone()),
                        A2aTaskState::Canceled,
                        reason,
                        project_id,
                        autonomy_mode,
                        "orchestrator_thread",
                    ))
                }
            }
        })
    }
}

fn lookup_task(state: &AppState, task_id: &str) -> Result<MappedTarget, String> {
    state
        .a2a_registry
        .tasks
        .lock()
        .ok()
        .and_then(|m| m.get(task_id).cloned())
        .ok_or_else(|| format!("A2A task `{task_id}` not found."))
}

fn inspect_workflow_task(
    state: &AppState,
    task_id: &str,
    run_id: &str,
    project_id: &str,
    mode: AutonomyMode,
) -> Result<A2aTask, String> {
    let engine = state
        .runtime_http
        .workflow_engine()
        .ok_or_else(|| "Workflow engine is unavailable.".to_owned())?;
    let detail = engine.get(run_id).map_err(|e| e.to_string())?;
    let has_open_question = detail
        .steps
        .iter()
        .any(|s| s.kind == WorkflowStepKind::Ask && s.status == WorkflowStepStatus::Running);
    let st_str = detail.run.status.as_str();
    let a2a_state = if has_open_question {
        A2aTaskState::InputRequired
    } else {
        match st_str {
            "completed" => A2aTaskState::Completed,
            "stopped" => A2aTaskState::Failed,
            "cancelled" | "skipped" => A2aTaskState::Canceled,
            "waiting" | "paused" => A2aTaskState::InputRequired,
            _ => A2aTaskState::Working,
        }
    };
    Ok(build_task_dto(
        task_id,
        Some(run_id.to_owned()),
        a2a_state,
        detail.run.detail,
        project_id,
        mode,
        "workflow",
    ))
}

fn inspect_thread_task(
    state: &AppState,
    task_id: &str,
    thread_id: &str,
    project_id: &str,
    mode: AutonomyMode,
) -> Result<A2aTask, String> {
    let conn = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "Database mutex poisoned.".to_owned())?;
    let a2a_state = thread_task_state(&conn, thread_id)?;
    Ok(build_task_dto(
        task_id,
        Some(thread_id.to_owned()),
        a2a_state,
        None,
        project_id,
        mode,
        "orchestrator_thread",
    ))
}

fn build_task_dto(
    task_id: &str,
    session_id: Option<String>,
    state: A2aTaskState,
    message_text: Option<String>,
    project_id: &str,
    mode: AutonomyMode,
    backend_kind: &str,
) -> A2aTask {
    let message =
        message_text.map(|t| json!({ "role": "agent", "parts": [{ "type": "text", "text": t }] }));
    A2aTask {
        id: task_id.to_owned(),
        session_id,
        status: A2aTaskStatus {
            state,
            message,
            timestamp: utc_now_iso(),
        },
        metadata: json!({ "projectId": project_id, "autonomyMode": mode.as_str(), "backend": backend_kind }),
    }
}

fn thread_task_state(conn: &rusqlite::Connection, thread_id: &str) -> Result<A2aTaskState, String> {
    use rusqlite::OptionalExtension as _;
    let status_opt: Option<String> = conn
        .query_row(
            "SELECT status FROM orchestration_v2_projection_runs WHERE thread_id = ?1 ORDER BY ordinal DESC LIMIT 1",
            [thread_id],
            |r| r.get(0),
        )
        .optional().map_err(|e|format!("Failed to read task state: {e}"))?;
    let a2a_state = match status_opt.as_deref() {
        Some("completed") => A2aTaskState::Completed,
        Some("failed") => A2aTaskState::Failed,
        Some("cancelled" | "interrupted" | "stopped") => A2aTaskState::Canceled,
        Some("running" | "preparing" | "starting") => A2aTaskState::Working,
        Some("waiting") => A2aTaskState::InputRequired,
        _ => A2aTaskState::Submitted,
    };
    Ok(a2a_state)
}
#[cfg(test)]
#[path = "a2a_status_tests.rs"]
mod status_tests;
