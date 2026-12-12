//! Durable scheduled-task launches shared by timer, HTTP and RPC entry points.

use std::path::PathBuf;
use std::sync::Arc;

use jiff::{Timestamp, tz::TimeZone};
use legion_contracts::ids::{CommandId, MessageId, ScheduledTaskId, ThreadId};
use legion_contracts::orchestration::{
    CreationSource, InitialThreadMessage, OrchestrationActor, OrchestrationCommand,
};
use legion_orchestrator::Orchestrator;
use serde_json::{Value, json};
use tokio::sync::{Mutex, watch};

use crate::scheduled_task_schedule;
use crate::thread_launcher::{
    LaunchThreadRequest, ThreadLauncher, parse_interaction_mode_strict, parse_runtime_mode_strict,
};

#[cfg(test)]
#[path = "scheduled_tasks_tests.rs"]
mod tests;

/// Shared scheduler owning durable occurrence claims and launch ordering.
pub struct ScheduledTaskService {
    pub(crate) orchestrator: Arc<Orchestrator>,
    launcher: ThreadLauncher,
    launches: Mutex<()>,
    changes: watch::Sender<u64>,
}

impl ScheduledTaskService {
    /// Saves a task atomically with binding preservation and an idempotent command receipt.
    pub fn upsert(&self, payload: Value) -> Result<Value, String> {
        let result = crate::scheduled_task_edit::upsert(self, payload)?;
        self.notify_changed();
        Ok(result)
    }

    /// Enables or disables a task and updates its next occurrence atomically.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<Value, String> {
        crate::scheduled_task_store::set_enabled(self, id, enabled)
    }

    /// Deletes a task and cancels accepted webhook windows that have not started.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        crate::scheduled_task_store::delete(self, id)
    }
    /// Reads one scheduled task inside an existing transaction.
    pub fn load_task(conn: &rusqlite::Connection, id: &str) -> Result<Option<Value>, String> {
        crate::scheduled_task_store::read_task(conn, id)
    }
    /// Creates an execution service using the normal project/worktree launcher.
    pub fn new(
        orchestrator: Arc<Orchestrator>,
        worktrees: PathBuf,
        settings: Option<PathBuf>,
    ) -> Self {
        Self {
            launcher: ThreadLauncher::new(Arc::clone(&orchestrator), worktrees)
                .with_settings_path(settings),
            orchestrator,
            launches: Mutex::new(()),
            changes: watch::channel(0).0,
        }
    }

    /// Watches committed task changes without missing changes during the initial read.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Invalidates task lists and the next due-time wait after a committed mutation.
    pub fn notify_changed(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// The environment's current IANA timezone used for fixed-time schedules.
    pub fn time_zone(&self) -> String {
        scheduled_task_schedule::zone_name()
    }

    /// Computes a strictly future occurrence using the current environment timezone.
    pub fn next_run_at(schedule: &Value) -> Result<Option<String>, String> {
        scheduled_task_schedule::next(schedule, Timestamp::now(), &TimeZone::system())
    }

    /// Loads a task with the public client wire shape.
    pub fn task(&self, id: &str) -> Result<Option<Value>, String> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|e| e.to_string())?;
        crate::scheduled_task_store::read_task(&conn, id)
    }

    /// Starts one idempotent occurrence after persisting its claim.
    pub async fn run(
        &self,
        id: &str,
        occurrence: &str,
        prompt: Option<&str>,
    ) -> Result<Value, String> {
        self.run_expected(id, occurrence, prompt, None).await
    }

    async fn run_expected(
        &self,
        id: &str,
        occurrence: &str,
        prompt: Option<&str>,
        expected_created_at: Option<&str>,
    ) -> Result<Value, String> {
        let _guard = self.launches.lock().await;
        let task = self.task(id)?.ok_or("Scheduled task not found")?;
        if expected_created_at.is_some_and(|expected| task["createdAt"].as_str() != Some(expected))
        {
            return Err("Scheduled task was replaced before this delivery ran".into());
        }
        let claimed = crate::scheduled_task_store::claim(self, &task, occurrence, prompt)?;
        let Some((execution, task)) = claimed else {
            return self
                .task(id)?
                .ok_or_else(|| "Scheduled task not found".into());
        };
        let launched = self.launch(&execution, &task).await;
        crate::scheduled_task_store::record_launch(
            self,
            &execution,
            &task,
            launched
                .as_ref()
                .map(String::as_str)
                .map_err(String::as_str),
        )?;
        self.notify_changed();
        self.reconcile()?;
        launched?;
        self.task(id)?
            .ok_or_else(|| "Scheduled task disappeared during launch".into())
    }

    async fn launch(&self, execution: &str, task: &Value) -> Result<String, String> {
        let tid = ThreadId::new(
            task["executionThreadId"]
                .as_str()
                .ok_or("Missing execution thread")?,
        )
        .map_err(|e| e.to_string())?;
        let command_id =
            CommandId::new(format!("scheduled:{execution}")).map_err(|e| e.to_string())?;
        let message_id =
            MessageId::new(format!("scheduled:{execution}:message")).map_err(|e| e.to_string())?;
        let scheduled_id = ScheduledTaskId::new(task["id"].as_str().ok_or("Missing task ID")?)
            .map_err(|e| e.to_string())?;
        let runtime_mode = parse_runtime_mode_strict(task["runtimeMode"].as_str().unwrap_or(""))
            .map_err(|e| e.to_string())?;
        let interaction_mode =
            parse_interaction_mode_strict(task["interactionMode"].as_str().unwrap_or(""))
                .map_err(|e| e.to_string())?;
        let model =
            serde_json::from_value(task["modelSelection"].clone()).map_err(|e| e.to_string())?;
        let prompt = task["prompt"].as_str().ok_or("Missing prompt")?.to_owned();
        let project = task["projectId"].as_str().ok_or("Missing project")?;
        self.launcher
            .resolve_project(project)
            .map_err(|e| e.to_string())?;
        if task["executionUsesExisting"] == true {
            let payload = json!({"type":"message.dispatch","commandId":command_id,"threadId":tid,"messageId":message_id,"createdBy":"system","creationSource":"server","scheduledTaskId":scheduled_id,"freshContext":task["threadMode"]=="fresh_session","text":prompt,"dispatchMode":{"type":"queue_after_active"}});
            let command: OrchestrationCommand =
                serde_json::from_value(payload).map_err(|e| e.to_string())?;
            self.orchestrator
                .dispatch_now(&command)
                .await
                .map_err(|e| e.to_string())?;
        } else {
            self.launcher
                .launch_thread(LaunchThreadRequest {
                    command_id,
                    created_by: OrchestrationActor::System,
                    creation_source: CreationSource::Server,
                    thread_id: Some(tid.clone()),
                    stable_launch_key: Some(format!("scheduled:{execution}")),
                    reuse_existing_thread: true,
                    project_id: project.to_owned(),
                    title: task["title"]
                        .as_str()
                        .unwrap_or("Scheduled task")
                        .to_owned(),
                    title_renamed: Some(true),
                    generate_title: Some(false),
                    model_selection: model,
                    runtime_mode,
                    interaction_mode,
                    workspace_strategy: serde_json::from_value(task["workspaceStrategy"].clone())
                        .map_err(|e| e.to_string())?,
                    workflow_run: None,
                    link_origin: None,
                    delegated_from: None,
                    initial_message: Some(InitialThreadMessage {
                        message_id: message_id.clone(),
                        text: prompt,
                        attachments: Vec::new(),
                        context: None,
                        title_seed: None,
                        scheduled_task_id: Some(scheduled_id),
                        sender_thread_id: None,
                        output_schema: None,
                        workspace_strategy: None,
                    }),
                })
                .await
                .map_err(|e| e.to_string())?;
        }
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT run_id FROM orchestration_v2_projection_messages WHERE message_id=?1",
            [message_id.as_str()],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    /// Reconciles execution statuses from committed orchestration projections.
    pub fn reconcile(&self) -> Result<(), String> {
        crate::scheduled_task_store::reconcile(self)
    }

    /// Starts recovery, due-time scheduling and event-driven completion observation.
    pub fn spawn(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let service = Arc::clone(self);
        let mut events = self.orchestrator.subscribe();
        let mut changes = self.subscribe();
        tokio::spawn(async move {
            loop {
                changes.borrow_and_update();
                if let Err(error) = service.recover().await {
                    eprintln!("Scheduled task recovery failed: {error}");
                }
                let delay = match crate::scheduled_task_store::next_due(&service) {
                    Ok(Some(at)) => at
                        .saturating_sub(Timestamp::now().as_millisecond())
                        .max(0)
                        .cast_unsigned(),
                    Ok(None) => 86_400_000,
                    Err(error) => {
                        eprintln!("Scheduled task lookup failed: {error}");
                        60_000
                    }
                };
                tokio::select! {
                    ()=tokio::time::sleep(std::time::Duration::from_millis(delay))=>{
                        if let Err(error)=service.run_due().await { eprintln!("Scheduled task execution failed: {error}"); }
                    }
                    event=async {
                        loop {
                            let event=events.recv().await?;
                            if matches!(event.event.payload,legion_contracts::orchestration::DomainEventPayload::RunUpdated {..}) {return Some(event);}
                        }
                    }=>{
                        if event.is_none(){break;}
                        if let Err(error)=service.reconcile(){eprintln!("Scheduled task settlement failed: {error}");}
                    }
                    notification=changes.changed()=>{if notification.is_err(){break;}}
                }
            }
        })
    }

    async fn recover(&self) -> Result<(), String> {
        self.process_webhooks().await?;
        let pending = crate::scheduled_task_store::pending(self)?;
        for (execution, task) in pending {
            let _guard = self.launches.lock().await;
            let exists = self
                .task(task["id"].as_str().ok_or("Missing recovery task ID")?)?
                .is_some_and(|current| current["createdAt"] == task["createdAt"]);
            let result = if exists {
                self.launch(&execution, &task).await
            } else {
                Err("Scheduled task was deleted or replaced before launch recovery".to_owned())
            };
            crate::scheduled_task_store::record_launch(
                self,
                &execution,
                &task,
                result.as_ref().map(String::as_str).map_err(String::as_str),
            )?;
        }
        self.reconcile()
    }

    /// Launches accepted webhook windows using their durable delivery identity.
    pub async fn process_webhooks(&self) -> Result<(), String> {
        let pending = crate::scheduled_task_store::pending_webhooks(self)?;
        for (delivery, task, request) in pending {
            let id = task["id"].as_str().ok_or("Missing pending webhook task")?;
            let current = self.task(id)?;
            let eligible = current.as_ref().is_some_and(|current| {
                current["createdAt"] == task["createdAt"]
                    && current["enabled"] == true
                    && current["schedule"]["type"] == "webhook"
            });
            let result = if eligible {
                self.run_expected(
                    id,
                    &format!("webhook:{delivery}"),
                    request["prompt"].as_str(),
                    task["createdAt"].as_str(),
                )
                .await
                .map(|_| ())
            } else {
                Err("Task was deleted, replaced, paused or changed trigger before webhook execution".to_owned())
            };
            crate::scheduled_task_store::settle_webhook(
                self,
                &delivery,
                result.as_ref().copied().map_err(String::as_str),
            )?;
        }
        Ok(())
    }

    /// Executes currently due occurrences, rescheduling stale fixed-time occurrences.
    pub async fn run_due(&self) -> Result<(), String> {
        let due = crate::scheduled_task_store::due(self)?;
        for (id, at) in due {
            if let Err(error) = self.run(&id, &format!("timer:{id}:{at}"), None).await {
                eprintln!("Scheduled task {id} failed: {error}");
                crate::scheduled_task_store::reschedule_failed(self, &id, &at, &error)?;
            }
        }
        Ok(())
    }
}
