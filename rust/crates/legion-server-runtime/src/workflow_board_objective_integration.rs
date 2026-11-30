use super::{ProjectWorkflowBoardService, now_ms};
use legion_contracts::workflow_board::{
    objective::ExecutionObjective, product::ProductTargetRequestError,
};
use legion_persistence::{
    execution_objective_repo::{self as repo, release_integration as integration},
    product_target_repo::ProductTargetError,
};

impl ProjectWorkflowBoardService {
    pub(crate) fn bind_objective_release_integration(
        &self,
        actor: &str,
        session: &str,
        input: &integration::BindRequest<'_>,
    ) -> Result<ExecutionObjective, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::super::product::internal_error())?;
        let result =
            integration::bind(&conn, actor, session, input, now_ms(), |conn, objective| {
                self.verify_objective_acceptances(conn, objective, &objective.accepted_changes)
            })
            .map_err(super::super::product::map_error)?;
        self.notify_project(&result.project_id);
        Ok(result)
    }

    pub(super) async fn dispatch_objective_integration(&self, id: &str) {
        let Ok(_collector) =
            crate::workflow_board_locks::try_acquire_objective_integration(&self.orchestrator, id)
        else {
            return;
        };
        let service = self.clone();
        let id = id.to_owned();
        let _ = tokio::task::spawn_blocking(move || service.run_objective_integration(&id)).await;
    }

    fn run_objective_integration(&self, id: &str) {
        let expected = self
            .get_execution_objective(id)
            .ok()
            .and_then(|objective| objective.release_integration);
        let Some(gate) = expected.as_ref() else {
            return;
        };
        if gate.observation_id.is_some() {
            return;
        }
        let result = self.collect_objective_integration(id, gate);
        if let Err(error) = result
            && let Ok(conn) = self.orchestrator.sink().db().lock()
            && repo::get_objective(&conn, id)
                .is_ok_and(|objective| objective.release_integration == expected)
        {
            let _ = repo::block_objective(&conn, id, &error.to_string());
        }
        if let Ok(value) = self.get_execution_objective(id) {
            self.notify_project(&value.project_id);
        }
    }

    fn collect_objective_integration(
        &self,
        id: &str,
        gate: &legion_contracts::workflow_board::objective::ObjectiveReleaseIntegration,
    ) -> Result<(), ProductTargetError> {
        {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            let objective =
                integration::validate(&conn, id, gate, self.environment_id.as_str(), now_ms())?;
            self.verify_objective_acceptances(&conn, &objective, &objective.accepted_changes)?;
        }
        let replayed = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            integration::replay(&conn, gate)?.is_some()
        };
        if !replayed {
            self.apply_release_command_guarded(
                &gate.actor,
                &gate.session_id,
                &gate.command,
                &|conn| {
                    let objective = integration::validate(
                        conn,
                        id,
                        gate,
                        self.environment_id.as_str(),
                        now_ms(),
                    )?;
                    self.verify_objective_acceptances(conn, &objective, &objective.accepted_changes)
                },
            )
            .map_err(|error| invalid(error.message))?;
        }
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| invalid("Database unavailable"))?;
        let objective =
            integration::validate(&conn, id, gate, self.environment_id.as_str(), now_ms())?;
        self.verify_objective_acceptances(&conn, &objective, &objective.accepted_changes)?;
        integration::finish(&conn, id, gate, self.environment_id.as_str(), now_ms())
    }
}
fn invalid(message: impl Into<String>) -> ProductTargetError {
    ProductTargetError::InvalidInput(message.into())
}
