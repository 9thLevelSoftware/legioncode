//! Bounded continuation through existing native Execute dispatch and settlement.
use super::ProjectWorkflowBoardService;
use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::objective::{
    AuthorizeExecutionObjectiveInput, ExecutionObjective, ExecutionObjectiveStatus,
    ObjectiveCheckoutBinding,
};
use legion_contracts::workflow_board::product::ProductTargetRequestError;
use legion_contracts::workflow_board::{WorkflowBoardStageRunStage, WorkflowBoardStartStageInput};
use legion_persistence::execution_objective_repo as repo;
use rusqlite::OptionalExtension;

#[path = "workflow_board_objective_automatic.rs"]
mod automatic;
#[path = "workflow_board_objective_integration.rs"]
mod integration;
#[path = "workflow_board_objective_process.rs"]
pub(crate) mod process;
#[path = "workflow_board_objective_release_checks.rs"]
mod release_checks;
#[path = "workflow_board_objective_review.rs"]
pub(crate) mod review;
#[path = "workflow_board_objective_ship.rs"]
mod ship;
#[path = "workflow_board_objective_verification.rs"]
mod verification;
pub(crate) use review::verify_launch as verify_objective_review_launch;

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
impl ProjectWorkflowBoardService {
    pub fn authorize_execution_objective(
        &self,
        actor: &str,
        session: &str,
        input: &AuthorizeExecutionObjectiveInput,
    ) -> Result<ExecutionObjective, ProductTargetRequestError> {
        if input.environment_id != self.environment_id.as_str() {
            return Err(super::product::map_error(
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    "Objective environment does not match this host".into(),
                ),
            ));
        }
        let _authority = crate::workflow_board_locks::try_acquire_product_edit(
            &self.orchestrator,
            &input.project_id,
        )
        .map_err(|()| super::product::internal_error())?;
        let value = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| super::product::internal_error())?;
            let project = legion_contracts::ids::ProjectId::new(&input.project_id)
                .map_err(|_| super::product::internal_error())?;
            super::product::require_project(&conn, &project)?;
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| super::product::map_error(e.into()))?;
            let objective = repo::authorize_objective(&conn, actor, session, input, now_ms())
                .map_err(super::product::map_error)?;
            let mut bindings = std::collections::BTreeMap::new();
            for task in &objective.tasks {
                if !bindings.contains_key(&task.card_id) {
                    bindings.insert(
                        task.card_id.clone(),
                        checkout_binding(&conn, &task.card_id)
                            .map_err(super::product::map_error)?,
                    );
                }
            }
            let bound = repo::bind_objective_checkouts(&conn, &objective.objective_id, bindings)
                .map_err(super::product::map_error)?;
            tx.commit()
                .map_err(|e| super::product::map_error(e.into()))?;
            bound
        };
        self.notify_project(&value.project_id);
        Ok(value)
    }
    pub fn get_execution_objective(
        &self,
        id: &str,
    ) -> Result<ExecutionObjective, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        repo::get_objective(&conn, id).map_err(super::product::map_error)
    }
    pub async fn set_execution_objective_status(
        &self,
        actor: &str,
        session: &str,
        id: &str,
        revision: u64,
        status: ExecutionObjectiveStatus,
    ) -> Result<ExecutionObjective, ProductTargetRequestError> {
        let _guard = self.objective_worker.lock().await;
        let value = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| super::product::internal_error())?;
            repo::set_objective_status(&conn, actor, session, id, revision, status, now_ms())
                .map_err(super::product::map_error)?
        };
        self.notify_project(&value.project_id);
        Ok(value)
    }
    pub async fn process_execution_objectives(&self) {
        self.process_objective_scope(None).await;
    }
    pub(crate) async fn process_project_execution_objectives(&self, project: &str) {
        self.process_objective_scope(Some(project)).await;
    }
    async fn process_objective_scope(&self, project: Option<&str>) {
        crate::workflow_board_turn_observer::result_recovery::recover_execute_waits(self).await;
        let worker_guard = self.objective_worker.lock().await;
        let ids = {
            let Ok(conn) = self.orchestrator.sink().db().lock() else {
                return;
            };
            let result = project.map_or_else(
                || repo::running_objective_ids(&conn),
                |p| repo::running_project_objective_ids(&conn, p),
            );
            let Ok(ids) = result else {
                return;
            };
            ids
        };
        for id in &ids {
            self.dispatch_objective(id).await;
        }
        drop(worker_guard);
        for id in ids {
            self.dispatch_automatic_verification(&id).await;
            self.dispatch_objective_review(&id).await;
            self.settle_objective_ship(&id).await;
            self.dispatch_objective_integration(&id).await;
            self.dispatch_objective_release_checks(&id).await;
        }
    }
    async fn dispatch_objective(&self, id: &str) {
        let (prepared, changed) = {
            let Ok(conn) = self.orchestrator.sink().db().lock() else {
                return;
            };
            let Ok(before) = repo::get_objective(&conn, id) else {
                return;
            };
            if repo::process_owner::reconcile(&conn, id, process::epoch()).is_err() {
                return;
            }
            if before.verification.as_ref().is_some_and(|gate| {
                gate.automatic == Some(true)
                    && gate.dispatch_claim.is_some()
                    && crate::workflow_board_locks::card_mutation_in_progress(
                        &self.orchestrator,
                        &gate.card_id,
                    )
            }) {
                return;
            }
            let result = repo::prepare_dispatch_with_verification(
                &conn,
                id,
                self.environment_id.as_str(),
                now_ms(),
                |conn, objective, gate| {
                    verification::verify(self.orchestrator_ref(), conn, objective, gate)
                },
            );
            let changed = repo::get_objective(&conn, id)
                .ok()
                .filter(|o| o.revision != before.revision)
                .map(|o| o.project_id);
            let prepared = match result {
                Ok(Some(d)) => {
                    let state:Result<Option<String>,_>=conn.query_row("SELECT status FROM workflow_board_stage_runs WHERE card_id=?1 AND stable_launch_key=?2 ORDER BY attempt DESC LIMIT 1",rusqlite::params![d.card_id,d.stable_launch_key],|r|r.get(0)).optional();
                    match state {
                        Ok(Some(status)) if status == "running" => None,
                        Err(_) => None,
                        _ => Some(d),
                    }
                }
                _ => None,
            };
            (prepared, changed)
        };
        if let Some(project) = changed {
            self.notify_project(&project);
        }
        let Some(prepared) = prepared else {
            return;
        };
        let Ok(card_id) = WorkflowCardId::new(&prepared.card_id) else {
            return;
        };
        let Ok(expected_revision) = u64::try_from(prepared.expected_revision) else {
            return;
        };
        let result = self
            .start_stage_internal(
                &WorkflowBoardStartStageInput {
                    card_id,
                    expected_revision,
                    stage: WorkflowBoardStageRunStage::Execute,
                    task_id: Some(prepared.task_id),
                    stable_launch_key: Some(prepared.stable_launch_key),
                    model_selection: None,
                    runtime_mode: None,
                    interaction_mode: None,
                    workspace_strategy: None,
                    acknowledge_unsupported_policies: None,
                    acknowledged_policies: None,
                },
                None,
            )
            .await;
        if let Err(error) = result
            && let Ok(conn) = self.orchestrator.sink().db().lock()
            && let Ok(before) = repo::get_objective(&conn, id)
        {
            let _ = repo::block_objective(&conn, id, &error.message);
            if repo::get_objective(&conn, id).is_ok_and(|o| o.revision != before.revision) {
                self.notify_project(&before.project_id);
            }
        }
    }
}

pub(crate) fn verify_objective_launch(
    env: &crate::workflow_board_stage_prep::StageLaunchEnv<'_>,
    card: &str,
    task: &str,
    key: &str,
) -> Result<(), legion_contracts::workflow_board::WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| crate::workflow_board_types::db_lock_err())?;
    if !legion_contracts::workflow_board::objective::is_objective_launch_key(key) {
        let detail = legion_persistence::workflow_board_repo::get_card_detail(&conn, card)
            .map_err(crate::workflow_board_types::map_repo_err)?;
        return repo::validate_manual_execute_admission(&conn,&detail.card.project_id).map_err(|e|legion_contracts::workflow_board::WorkflowBoardRequestError::new(legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition,e.to_string()));
    }
    let checked = (|| {
        repo::validate_dispatch_authority(&conn, key, card, task, env.environment_id, now_ms())?;
        let objective_id: String = conn.query_row(
            "SELECT objective_id FROM workflow_objective_dispatches WHERE stable_launch_key=?1",
            [key],
            |r| r.get(0),
        )?;
        let objective = repo::get_objective(&conn, &objective_id)?;
        let actual = checkout_binding(&conn, card)?;
        if objective.checkout_bindings.get(card) != Some(&actual) {
            return Err(
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    "Prepared checkout or branch changed; authorize a new objective".into(),
                ),
            );
        }
        Ok(())
    })();
    checked.map_err(|e:legion_persistence::product_target_repo::ProductTargetError|legion_contracts::workflow_board::WorkflowBoardRequestError::new(legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition,e.to_string()))
}

fn checkout_binding(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<ObjectiveCheckoutBinding, legion_persistence::product_target_repo::ProductTargetError> {
    let detail =
        legion_persistence::workflow_board_repo::get_card_detail(conn, card).map_err(|e| {
            legion_persistence::product_target_repo::ProductTargetError::InvalidInput(e.to_string())
        })?;
    let root =
        crate::workflow_board_fs::resolve_card_workspace_root(conn, &detail.card).map_err(|e| {
            legion_persistence::product_target_repo::ProductTargetError::InvalidInput(e.message)
        })?;
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map_err(|e| {
            legion_persistence::product_target_repo::ProductTargetError::InvalidInput(e.to_string())
        })?;
    let branch_ref = if output.status.success() {
        let symbolic = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["symbolic-ref", "-q", "HEAD"])
            .output()
            .map_err(|e| {
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    e.to_string(),
                )
            })?;
        let resolved = if symbolic.status.success() {
            symbolic
        } else {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["rev-parse", "--verify", "HEAD"])
                .output()
                .map_err(|e| {
                    legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                        e.to_string(),
                    )
                })?
        };
        if !resolved.status.success() {
            return Err(
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    "Cannot identify prepared checkout branch".into(),
                ),
            );
        }
        Some(String::from_utf8_lossy(&resolved.stdout).trim().to_owned())
    } else {
        let detail = String::from_utf8_lossy(&output.stderr);
        if !detail.contains("not a git repository") {
            return Err(
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    "Cannot identify prepared workspace Git state".into(),
                ),
            );
        }
        None
    };
    Ok(ObjectiveCheckoutBinding {
        workspace_root: root.to_string_lossy().into_owned(),
        branch_ref,
    })
}
