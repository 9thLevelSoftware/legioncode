#![forbid(unsafe_code)]
//! Unified `WorkbenchService` facade orchestrating all 12 `workbench.*` RPC operations,
//! `hermes-workflows` YAML importing (`legion_workflows::hermes_yaml`), and MCP sensor reporting.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::{
    ArchiveBundleRecord, ContextPackReport, HarnessHealthReport, HermesYamlImportInput,
    HermesYamlImportResult, LessonProposal, RuntimeQualificationRecord, SensorSummary,
    WorkbenchArchiveRunInput, WorkbenchGetContextPackInput, WorkbenchGetHarnessHealthInput,
    WorkbenchListArchivesInput, WorkbenchListArchivesResult, WorkbenchListLessonsInput,
    WorkbenchListLessonsResult, WorkbenchProposeLessonInput, WorkbenchQualifyRuntimeInput,
    WorkbenchRefreshContextPackInput, WorkbenchRequestError, WorkbenchRequestErrorCode,
    WorkbenchResolveLessonInput, WorkbenchResolveLessonResult, WorkbenchSetAutonomyModeInput,
    WorkbenchSetAutonomyModeResult, WorkbenchUpdateHarnessPolicyInput,
    WorkbenchUpdateHarnessPolicyResult,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_workflows::definitions::WorkflowDefinitionsManager;
use legion_workflows::types::WorkflowError;
use rusqlite::Connection;

use crate::aegis_bridge::update_harness_policy;
use crate::archive_service::{archive_run_service, list_archives_service};
use crate::codify_service::{list_lessons_with_synthesis, propose_lesson, resolve_lesson_human};
use crate::codify_templates::validate_codify_target_path;
use crate::context_pack::{get_or_compute_context_pack, internal_wb, refresh_context_pack};
use crate::qualification::qualify_runtime;
use crate::workbench_sensors::{
    ReportSensorInput, build_harness_health_report, record_reported_sensor, set_autonomy_mode,
};
use crate::workflow_board_fs::is_symlink_or_reparse_point;

/// Live Four-Layer Harness & Loop Workbench service shared across WS RPC and `/mcp`.
#[derive(Clone)]
pub struct WorkbenchService {
    db: Arc<StdMutex<Connection>>,
    workflow_manager: Option<Arc<WorkflowDefinitionsManager>>,
}

impl WorkbenchService {
    /// Constructs a new [`WorkbenchService`] backed by `db` and optional `workflow_manager`.
    #[must_use]
    pub fn new(
        db: Arc<StdMutex<Connection>>,
        workflow_manager: Option<Arc<WorkflowDefinitionsManager>>,
    ) -> Self {
        Self {
            db,
            workflow_manager,
        }
    }

    /// Handles `workbench.getContextPack`.
    pub fn get_context_pack(
        &self,
        input: &WorkbenchGetContextPackInput,
        feedback_enabled: bool,
    ) -> Result<ContextPackReport, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        get_or_compute_context_pack(&conn, input, feedback_enabled)
    }

    /// Handles `workbench.refreshContextPack`.
    pub fn refresh_context_pack(
        &self,
        input: &WorkbenchRefreshContextPackInput,
        feedback_enabled: bool,
    ) -> Result<ContextPackReport, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        refresh_context_pack(&conn, input, feedback_enabled)
    }

    /// Handles `workbench.getHarnessHealth`.
    pub async fn get_harness_health(
        &self,
        input: &WorkbenchGetHarnessHealthInput,
    ) -> Result<HarnessHealthReport, WorkbenchRequestError> {
        build_harness_health_report(&self.db, input).await
    }

    /// Handles `workbench.setAutonomyMode` (human client caller required).
    pub fn set_autonomy_mode(
        &self,
        caller_kind: RpcCallerKind,
        input: &WorkbenchSetAutonomyModeInput,
    ) -> Result<WorkbenchSetAutonomyModeResult, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        set_autonomy_mode(&conn, caller_kind, input)
    }

    /// Handles `workbench.updateHarnessPolicy` (human client caller required).
    pub fn update_harness_policy(
        &self,
        caller_kind: RpcCallerKind,
        input: &WorkbenchUpdateHarnessPolicyInput,
    ) -> Result<WorkbenchUpdateHarnessPolicyResult, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        update_harness_policy(&conn, caller_kind, input)
    }

    /// Handles `workbench.qualifyRuntime`.
    pub async fn qualify_runtime(
        &self,
        input: &WorkbenchQualifyRuntimeInput,
    ) -> Result<RuntimeQualificationRecord, WorkbenchRequestError> {
        qualify_runtime(&self.db, input).await
    }

    /// Handles `workbench.listLessons` (with automatic recurring incident synthesis).
    pub fn list_lessons(
        &self,
        input: &WorkbenchListLessonsInput,
    ) -> Result<WorkbenchListLessonsResult, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        list_lessons_with_synthesis(&conn, input)
    }

    /// Handles `workbench.proposeLesson` (callable by both human clients and scoped agents).
    pub fn propose_lesson(
        &self,
        input: &WorkbenchProposeLessonInput,
    ) -> Result<LessonProposal, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        propose_lesson(&conn, input)
    }

    /// Handles `workbench.resolveLesson` (`approve` / `dismiss` / `apply`, human client caller required).
    pub fn resolve_lesson(
        &self,
        caller_kind: RpcCallerKind,
        resolved_by: &str,
        input: &WorkbenchResolveLessonInput,
    ) -> Result<WorkbenchResolveLessonResult, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        resolve_lesson_human(&conn, caller_kind, resolved_by, input)
    }

    /// Handles `workbench.listArchives`.
    pub fn list_archives(
        &self,
        input: &WorkbenchListArchivesInput,
    ) -> Result<WorkbenchListArchivesResult, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        list_archives_service(&conn, input)
    }

    /// Handles `workbench.archiveRun`.
    pub fn archive_run(
        &self,
        input: &WorkbenchArchiveRunInput,
        feedback_enabled: bool,
    ) -> Result<ArchiveBundleRecord, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        archive_run_service(&conn, input, feedback_enabled)
    }

    /// Handles `workbench.importHermesYaml` via `legion_workflows::hermes_yaml::import_hermes_yaml`.
    pub fn import_hermes_yaml(
        &self,
        input: &HermesYamlImportInput,
    ) -> Result<HermesYamlImportResult, WorkbenchRequestError> {
        validate_codify_target_path(&input.file_name)?;
        let ws_root = {
            let conn = self.lock_db()?;
            let proj = find_project_by_id_or_workspace(&*conn, input.project_id.as_str())
                .map_err(|e| internal_wb(e.to_string()))?
                .ok_or_else(|| {
                    WorkbenchRequestError::new(
                        WorkbenchRequestErrorCode::ProjectNotFound,
                        format!("Project `{}` was not found", input.project_id.as_str()),
                    )
                })?;
            PathBuf::from(proj.workspace_root)
        };
        if input.dry_run != Some(true) {
            let meta = fs::symlink_metadata(&ws_root).map_err(|_| {
                WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::ProjectNotFound,
                    format!("Workspace root `{}` does not exist", ws_root.display()),
                )
            })?;
            if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
                return Err(WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::PolicyDenied,
                    "Refusing to write Hermes YAML into symlinked workspace root",
                ));
            }
        }
        let normalized = normalize_hermes_input(input);
        legion_workflows::hermes_yaml::import_hermes_yaml(
            &normalized,
            Some(&ws_root),
            self.workflow_manager.as_deref(),
        )
        .map_err(map_workflow_import_err)
    }

    /// Records a sensor status update from `legion_workbench_report_sensor`.
    pub fn report_sensor(
        &self,
        input: &ReportSensorInput,
    ) -> Result<SensorSummary, WorkbenchRequestError> {
        let conn = self.lock_db()?;
        record_reported_sensor(&conn, input)
    }

    fn lock_db(&self) -> Result<std::sync::MutexGuard<'_, Connection>, WorkbenchRequestError> {
        self.db
            .lock()
            .map_err(|_| internal_wb("Database mutex poisoned"))
    }
}

fn normalize_hermes_input(input: &HermesYamlImportInput) -> HermesYamlImportInput {
    let Ok(mut doc) = legion_workflows::hermes_yaml_parser::parse_yaml_value(&input.yaml_source)
    else {
        return input.clone();
    };
    let mut changed = false;
    let fill_node = |id: &str, obj: &mut serde_json::Map<String, serde_json::Value>| -> bool {
        let kind = obj
            .get("type")
            .or_else(|| obj.get("kind"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim);
        let has_prompt = ["prompt", "brief", "goal"].iter().any(|k| {
            obj.get(*k)
                .and_then(serde_json::Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        });
        if kind == Some("agent_task") && !has_prompt {
            obj.insert(
                "prompt".to_owned(),
                serde_json::Value::String(format!("Execute agent_task `{id}`")),
            );
            true
        } else {
            false
        }
    };
    if let Some(nodes) = doc.get_mut("nodes") {
        match nodes {
            serde_json::Value::Object(map) => {
                for (id, val) in map.iter_mut() {
                    if let Some(obj) = val.as_object_mut() {
                        changed |= fill_node(id, obj);
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for item in arr.iter_mut() {
                    if let Some(obj) = item.as_object_mut() {
                        let id = obj
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("step")
                            .to_owned();
                        changed |= fill_node(&id, obj);
                    }
                }
            }
            _ => {}
        }
    }
    if changed && let Ok(serialized) = serde_json::to_string_pretty(&doc) {
        let mut copy = input.clone();
        copy.yaml_source = serialized;
        return copy;
    }
    input.clone()
}

fn map_workflow_import_err(err: WorkflowError) -> WorkbenchRequestError {
    match err {
        WorkflowError::Input { ref problem } => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::YamlParseError, problem.clone())
        }
        WorkflowError::Storage { ref message } => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::InternalError, message.clone())
        }
        other => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::YamlParseError, other.to_string())
        }
    }
}
