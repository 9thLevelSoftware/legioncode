use super::ProjectWorkflowBoardService;
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::objective::AuthorizeExecutionObjectiveInput;
use legion_contracts::workflow_board::objective_rpc::{
    ExecutionObjectiveAction, ExecutionObjectiveCommandInput, ExecutionObjectiveProjection,
};
use legion_contracts::workflow_board::product::{
    ProductTargetErrorCode, ProductTargetRequestError,
};
use rusqlite::OptionalExtension as _;

impl ProjectWorkflowBoardService {
    pub fn get_project_execution_objective(
        &self,
        project: &ProjectId,
    ) -> Result<Option<ExecutionObjectiveProjection>, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        super::product::require_project(&conn, project)?;
        let id:Option<String>=conn.query_row("SELECT objective_id FROM workflow_execution_objectives WHERE project_id=?1 ORDER BY rowid DESC LIMIT 1",[project.as_str()],|row|row.get(0)).optional().map_err(|_|super::product::internal_error())?;
        id.map(|id| {
            legion_persistence::execution_objective_repo::get_objective(&conn, &id)
                .map_err(super::product::map_error)
                .and_then(|value| project_objective(&conn, value))
        })
        .transpose()
    }
    pub async fn apply_execution_objective_command(
        &self,
        actor: &str,
        session: &str,
        input: &ExecutionObjectiveCommandInput,
    ) -> Result<ExecutionObjectiveProjection, ProductTargetRequestError> {
        {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| super::product::internal_error())?;
            super::product::require_project(&conn, &input.project_id)?;
        }
        let value = match &input.action {
            ExecutionObjectiveAction::BindReleaseChecks { .. } => {
                self.bind_objective_release_checks(actor, session, input)?
            }
            ExecutionObjectiveAction::BindReleaseIntegration {
                objective_id,
                expected_revision,
                expected_release_revision,
                candidate_id,
                candidate_digest,
            } => {
                let existing = self.get_execution_objective(objective_id)?;
                if existing.project_id != input.project_id.as_str() {
                    return Err(ProductTargetRequestError::new(
                        ProductTargetErrorCode::InvalidInput,
                        "Objective belongs to another project",
                    ));
                }
                self.bind_objective_release_integration(actor, session, &legion_persistence::execution_objective_repo::release_integration::BindRequest { id: objective_id, revision: *expected_revision, release_revision: *expected_release_revision, candidate_id, candidate_digest, environment: self.environment_id.as_str() })?
            }
            ExecutionObjectiveAction::Authorize {
                objective_id,
                card_ids,
                max_dispatches,
                verification,
                review,
                reviews,
                wait_for_change_acceptance,
            } => self.authorize_execution_objective(
                actor,
                session,
                &AuthorizeExecutionObjectiveInput {
                    objective_id: objective_id.clone(),
                    project_id: input.project_id.as_str().to_owned(),
                    environment_id: self.environment_id.as_str().to_owned(),
                    card_ids: card_ids.clone(),
                    max_dispatches: *max_dispatches,
                    verification: verification.clone(),
                    review: review.clone(),
                    reviews: reviews.clone(),
                    wait_for_change_acceptance: *wait_for_change_acceptance,
                },
            )?,
            ExecutionObjectiveAction::SetStatus {
                objective_id,
                expected_revision,
                status,
            } => {
                let existing = self.get_execution_objective(objective_id)?;
                if existing.project_id != input.project_id.as_str()
                    || existing.environment_id != self.environment_id.as_str()
                {
                    return Err(ProductTargetRequestError::new(
                        ProductTargetErrorCode::InvalidInput,
                        "Execution objective belongs to another project or environment.",
                    ));
                }
                self.set_execution_objective_status(
                    actor,
                    session,
                    objective_id,
                    *expected_revision,
                    (*status).into(),
                )
                .await?
            }
        };
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        project_objective(&conn, value)
    }
}
fn project_objective(
    conn: &rusqlite::Connection,
    value: legion_contracts::workflow_board::objective::ExecutionObjective,
) -> Result<ExecutionObjectiveProjection, ProductTargetRequestError> {
    let allowed = legion_persistence::execution_objective_repo::release_checks::can_reauthorize(
        conn,
        &value,
        super::objective::now_ms(),
    )
    .map_err(super::product::map_error)?;
    let mut projection: ExecutionObjectiveProjection = value.into();
    if let Some(gate) = &mut projection.release_checks {
        let project =
            ProjectId::new(&projection.project_id).map_err(|_| super::product::internal_error())?;
        let idle = super::release::release_project_root(conn, &project)
            .ok()
            .and_then(|root| {
                root.to_str()
                    .and_then(crate::workflow_board_execute_admission::checkout_identity)
            })
            .is_some_and(|checkout| {
                crate::workflow_board_execute_admission::checkout_has_active_writer(conn, &checkout)
                    .is_ok_and(|active| !active)
            });
        gate.can_reauthorize = allowed && idle;
    }
    Ok(projection)
}
