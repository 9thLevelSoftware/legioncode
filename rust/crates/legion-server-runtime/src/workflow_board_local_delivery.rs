use crate::ProjectWorkflowBoardService;
use legion_contracts::{
    ids::ProjectId,
    permissions::EnvironmentScope,
    workflow_board::{
        product::{ProductTargetErrorCode, ProductTargetRequestError as Error},
        release::{
            ProductReleaseAction as Action, ProductReleaseCommandInput as Command,
            ProductReleaseDeliveryOperation as Operation,
            ProductReleaseDeliveryOutcomeKind as Outcome, ProductReleaseDeliveryStatus as Status,
            ProductReleaseSnapshot as Snapshot, WorkflowBoardLocalDeliveryInput as Input,
            WorkflowBoardLocalDeliveryObservation as Observation,
        },
    },
};
use legion_workflows::sha256_prefixed;
#[path = "workflow_board_local_delivery_target.rs"]
mod target;
pub use target::LocalDeliveryTarget;
type Result<T> = std::result::Result<T, Error>;
pub struct LocalDeliveryAttempt {
    input: Input,
    operation: Operation,
    target: LocalDeliveryTarget,
}
fn denied(message: impl Into<String>) -> Error {
    Error::new(ProductTargetErrorCode::InvalidTransition, message)
}
impl ProjectWorkflowBoardService {
    pub fn begin_local_delivery(
        &self,
        actor: &str,
        session: &str,
        input: &Input,
        target: &LocalDeliveryTarget,
    ) -> Result<LocalDeliveryAttempt> {
        human(self, actor, session)?;
        let (snapshot, operation) = read_operation(self, input)?;
        if operation.status != Status::Authorized || operation.authorized_by != actor {
            return Err(denied(
                "Exact unstarted configured-target human authorization required",
            ));
        }
        if operation.operation != target.operation() {
            return Err(denied(format!(
                "Authorize the exact configured local target operation {} before running delivery",
                target.operation()
            )));
        }
        // Validate configured target and source before reserving the operation.
        require_target_scope(self, &input.project_id, target)?;
        target
            .validate(input.project_id.as_str(), &operation)
            .map_err(denied)?;
        apply_native(
            self,
            actor,
            session,
            &command(
                input,
                &snapshot,
                Action::StartDelivery {
                    operation_id: input.operation_id.clone(),
                    operation_digest: input.operation_digest.clone(),
                },
                "start",
                actor,
                session,
            )?,
            &|conn| {
                target_scope(conn, input, target).map_err(repo_error)?;
                target
                    .validate(input.project_id.as_str(), &operation)
                    .map_err(
                        legion_persistence::product_target_repo::ProductTargetError::InvalidInput,
                    )
            },
        )?;
        let (_, operation) = read_operation(self, input)?;
        Ok(LocalDeliveryAttempt {
            input: input.clone(),
            operation,
            target: target.clone(),
        })
    }
    pub fn query_local_delivery(
        &self,
        actor: &str,
        session: &str,
        input: &Input,
        target: &LocalDeliveryTarget,
    ) -> Result<Observation> {
        human(self, actor, session)?;
        let (_, operation) = read_operation(self, input)?;
        require_target_scope(self, &input.project_id, target)?;
        Ok(target.query(input.project_id.as_str(), &operation))
    }
    pub fn reconcile_local_delivery(
        &self,
        actor: &str,
        session: &str,
        input: &Input,
        target: &LocalDeliveryTarget,
    ) -> Result<(Observation, Snapshot)> {
        human(self, actor, session)?;
        let (snapshot, operation) = read_operation(self, input)?;
        require_target_scope(self, &input.project_id, target)?;
        let observation = target.query(input.project_id.as_str(), &operation);
        if !matches!(operation.status, Status::Started | Status::Unknown) {
            return Ok((observation, snapshot));
        }
        if operation.status == Status::Unknown && matches!(observation, Observation::Unknown { .. })
        {
            return Ok((observation, snapshot));
        }
        let (outcome, remote) = match &observation {
            Observation::Delivered {
                target_receipt_digest,
                ..
            } => (Outcome::Delivered, Some(target_receipt_digest.clone())),
            Observation::Unknown { .. } => (Outcome::Unknown, None),
        };
        let action=Action::RecordDeliveryOutcome {operation_id:input.operation_id.clone(),operation_digest:input.operation_digest.clone(),outcome,artifact_identity:operation.artifact_identity.clone(),source_identity:operation.source_identity.clone(),destination:operation.destination.clone(),procedure:operation.procedure.clone(),observation_summary:match &observation {Observation::Delivered{..}=>"The first-party local target's exact operation commitment and installed artifact bytes were independently queried".into(),Observation::Unknown{note}=>note.clone()},limitations:"Local immutable artifact installation only; no application execution, network publication, availability guarantee or general target reconciliation".into(),remote_identity:remote};
        let command = command(input, &snapshot, action, "query", actor, session)?;
        let expected = observation.clone();
        let result = apply_native(self, actor, session, &command, &|conn| {
            if !legion_persistence::auth_records::active_human_session_grants(
                conn,
                actor,
                session,
                EnvironmentScope::OrchestrationOperate,
                crate::http_auth::now_unix_ms(),
            )
            .map_err(|e| {
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    e.to_string(),
                )
            })? {
                return Err(
                    legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                        "Current human authority required".into(),
                    ),
                );
            }
            target_scope(conn, input, target).map_err(|error| {
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    error.message,
                )
            })?;
            if target.query(input.project_id.as_str(), &operation) != expected {
                return Err(
                    legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                        "Local target changed before reconciliation".into(),
                    ),
                );
            }
            Ok(())
        })?;
        Ok((observation, result))
    }
}
impl LocalDeliveryAttempt {
    pub fn perform(
        self,
        service: &ProjectWorkflowBoardService,
        actor: &str,
        session: &str,
    ) -> Result<Observation> {
        human(service, actor, session)?;
        let (_, current) = read_operation(service, &self.input)?;
        if current != self.operation
            || current.status != Status::Started
            || current.authorized_by != actor
        {
            return Err(denied(
                "The exact started local delivery attempt is no longer current",
            ));
        }
        let conn = service
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| denied("Database unavailable"))?;
        let tx =
            rusqlite::Transaction::new_unchecked(&conn, rusqlite::TransactionBehavior::Immediate)
                .map_err(|_| denied("Delivery transaction unavailable"))?;
        if !legion_persistence::auth_records::active_human_session_grants(
            &tx,
            actor,
            session,
            EnvironmentScope::OrchestrationOperate,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(|_| denied("Human authority unavailable"))?
        {
            return Err(denied("Delivery authority changed"));
        }
        legion_persistence::product_release_repo::require_local_target_dispatch(
            &tx,
            self.input.project_id.as_str(),
            &current,
        )
        .map_err(|error| denied(error.to_string()))?;
        target_scope(&tx, &self.input, &self.target)?;
        let original:String=tx.query_row("SELECT authorized_session FROM product_release_delivery_operations WHERE project_id=?1 AND operation_id=?2",rusqlite::params![self.input.project_id.as_str(),self.input.operation_id],|r|r.get(0)).map_err(|_|denied("Delivery authority unavailable"))?;
        if original != session {
            return Err(denied(
                "The exact initiating human session is required before target acceptance",
            ));
        }
        let observed = self
            .target
            .install(self.input.project_id.as_str(), &current)
            .map_err(denied)?;
        tx.commit().map_err(|_| {
            denied(
                "Delivery reservation transaction unavailable; query exact target before any retry",
            )
        })?;
        Ok(observed)
    }
}
fn repo_error(error: Error) -> legion_persistence::product_target_repo::ProductTargetError {
    legion_persistence::product_target_repo::ProductTargetError::InvalidInput(error.message)
}
fn apply_native(
    service: &ProjectWorkflowBoardService,
    actor: &str,
    session: &str,
    input: &Command,
    guard: &dyn Fn(
        &rusqlite::Connection,
    ) -> std::result::Result<
        (),
        legion_persistence::product_target_repo::ProductTargetError,
    >,
) -> Result<Snapshot> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| denied("Database unavailable"))?;
    let result = legion_persistence::product_release_repo::apply_local_target_command_guarded(
        &conn,
        input,
        actor,
        session,
        &crate::outbox_state::utc_now_iso(),
        &|conn| {
            if !legion_persistence::auth_records::active_human_session_grants(
                conn,
                actor,
                session,
                EnvironmentScope::OrchestrationOperate,
                crate::http_auth::now_unix_ms(),
            )
            .map_err(|e| {
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    e.to_string(),
                )
            })? {
                return Err(
                    legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                        "Current human authority required".into(),
                    ),
                );
            }
            guard(conn)
        },
    )
    .map_err(|error| denied(error.to_string()))?;
    drop(conn);
    service.notify_project_change(input.project_id.as_str());
    Ok(result)
}

fn require_target_scope(
    service: &ProjectWorkflowBoardService,
    project: &ProjectId,
    target: &LocalDeliveryTarget,
) -> Result<()> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| denied("Database unavailable"))?;
    target_scope_for_project(&conn, project, target)
}
fn target_scope(
    conn: &rusqlite::Connection,
    input: &Input,
    target: &LocalDeliveryTarget,
) -> Result<()> {
    target_scope_for_project(conn, &input.project_id, target)
}
fn target_scope_for_project(
    conn: &rusqlite::Connection,
    project: &ProjectId,
    target: &LocalDeliveryTarget,
) -> Result<()> {
    let workspace:String=conn.query_row("SELECT workspace_root FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL",[project.as_str()],|r|r.get(0)).map_err(|_|denied("Project checkout unavailable"))?;
    target
        .outside_workspace(std::path::Path::new(&workspace))
        .map_err(denied)
}

fn human(service: &ProjectWorkflowBoardService, actor: &str, session: &str) -> Result<()> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| denied("Database unavailable"))?;
    if !legion_persistence::auth_records::active_human_session_grants(
        &conn,
        actor,
        session,
        EnvironmentScope::OrchestrationOperate,
        crate::http_auth::now_unix_ms(),
    )
    .map_err(|_| denied("Human authority unavailable"))?
    {
        return Err(denied(
            "A current persisted human operation grant is required",
        ));
    }
    Ok(())
}
fn read_operation(
    service: &ProjectWorkflowBoardService,
    input: &Input,
) -> Result<(Snapshot, Operation)> {
    let snapshot = service.get_release(&input.project_id)?;
    let op = snapshot
        .delivery_operations
        .iter()
        .find(|v| v.operation_id == input.operation_id && v.digest == input.operation_digest)
        .cloned()
        .ok_or_else(|| denied("Exact project delivery operation not found"))?;
    Ok((snapshot, op))
}
fn command(
    input: &Input,
    snapshot: &Snapshot,
    action: Action,
    phase: &str,
    actor: &str,
    session: &str,
) -> Result<Command> {
    let id = sha256_prefixed(
        &serde_json::to_vec(&(
            input,
            phase,
            &action,
            actor,
            sha256_prefixed(session.as_bytes()),
        ))
        .map_err(|_| denied("Delivery command encoding failed"))?,
    );
    Ok(Command {
        project_id: ProjectId::new(input.project_id.as_str())
            .map_err(|_| denied("Project identity invalid"))?,
        command_id: if matches!(action, Action::StartDelivery { .. }) {
            format!("local-target-start-{}", uuid::Uuid::new_v4().simple())
        } else {
            format!("local-target:{id}")
        },
        expected_revision: snapshot.revision,
        expected_baseline_id: snapshot.current_baseline_id.clone(),
        action,
    })
}

#[cfg(test)]
#[path = "workflow_board_local_delivery_guard_tests.rs"]
mod tests;

#[path = "workflow_board_local_delivery_config.rs"]
mod config;
