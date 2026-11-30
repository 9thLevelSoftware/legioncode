use super::{ProjectWorkflowBoardService, now_ms};
use legion_contracts::workflow_board::{
    objective::{ExecutionObjective, ObjectiveReleaseChecks},
    objective_rpc::ExecutionObjectiveCommandInput,
    product::ProductTargetRequestError,
};
use legion_persistence::{
    execution_objective_repo::{self as repo, release_checks as checks},
    product_target_repo::ProductTargetError,
};

impl ProjectWorkflowBoardService {
    pub(crate) fn bind_objective_release_checks(
        &self,
        actor: &str,
        session: &str,
        input: &ExecutionObjectiveCommandInput,
    ) -> Result<ExecutionObjective, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::super::product::internal_error())?;
        let value = checks::bind(
            &conn,
            actor,
            session,
            input,
            self.environment_id.as_str(),
            now_ms(),
            |conn, objective| {
                self.verify_objective_acceptances(conn, objective, &objective.accepted_changes)
            },
        )
        .map_err(super::super::product::map_error)?;
        self.notify_project(&value.project_id);
        Ok(value)
    }
    pub(super) async fn dispatch_objective_release_checks(&self, id: &str) {
        let Ok(_collector) =
            crate::workflow_board_locks::try_acquire_objective_integration(&self.orchestrator, id)
        else {
            return;
        };
        let Some(gate) = self
            .get_execution_objective(id)
            .ok()
            .and_then(|objective| objective.release_checks)
        else {
            return;
        };
        if gate.cursor >= gate.targets.len() {
            return;
        }
        if let Err(error) = self.collect_objective_release_check(id, &gate).await
            && let Ok(conn) = self.orchestrator.sink().db().lock()
            && repo::get_objective(&conn, id)
                .is_ok_and(|objective| objective.release_checks.as_ref() == Some(&gate))
        {
            let _ = repo::block_objective(&conn, id, &error.to_string());
        }
        if let Ok(value) = self.get_execution_objective(id) {
            self.notify_project(&value.project_id);
        }
    }
    fn validate_release_checks(
        &self,
        conn: &rusqlite::Connection,
        id: &str,
        gate: &ObjectiveReleaseChecks,
    ) -> Result<(), ProductTargetError> {
        let objective = checks::validate(conn, id, gate, self.environment_id.as_str(), now_ms())?;
        let project = legion_contracts::ids::ProjectId::new(&objective.project_id)
            .map_err(|_| invalid("Invalid project"))?;
        let root = super::super::release::release_project_root(conn, &project)
            .map_err(|error| invalid(&error.message))?;
        let checkout = root
            .to_str()
            .and_then(crate::workflow_board_execute_admission::checkout_identity)
            .ok_or_else(|| invalid("Physical release checkout unavailable"))?;
        self.verify_objective_acceptances_with_held_checkout(
            conn,
            &objective,
            &objective.accepted_changes,
            Some(&checkout),
        )?;
        Self::verify_objective_release_check_endpoints(conn, gate, &root)
    }
    async fn collect_objective_release_check(
        &self,
        id: &str,
        gate: &ObjectiveReleaseChecks,
    ) -> Result<(), ProductTargetError> {
        let guard = |conn: &rusqlite::Connection| self.validate_release_checks(conn, id, gate);
        let replayed = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            guard(&conn)?;
            checks::observation_committed(&conn, gate)?
        };
        if !replayed {
            self.run_release_native_check_guarded(
                &gate.actor,
                &gate.session_id,
                &gate.targets[gate.cursor].input,
                &guard,
            )
            .await
            .map_err(|error| ProductTargetError::InvalidInput(error.message))?;
        }
        let command = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            guard(&conn)?;
            checks::observation(&conn, gate)?
        };
        let service = self.clone();
        let id = id.to_owned();
        let gate = gate.clone();
        tokio::task::spawn_blocking(move || {
            service.record_objective_release_check(&id, &gate, &command)
        })
        .await
        .map_err(|_| invalid("Check observation worker interrupted"))?
    }
    fn record_objective_release_check(
        &self,
        id: &str,
        gate: &ObjectiveReleaseChecks,
        command: &legion_contracts::workflow_board::release::ProductReleaseCommandInput,
    ) -> Result<(), ProductTargetError> {
        let root = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            super::super::release::release_project_root(&conn, &command.project_id)
                .map_err(|error| invalid(&error.message))?
        };
        let checkout = root
            .to_str()
            .and_then(crate::workflow_board_execute_admission::checkout_identity)
            .ok_or_else(|| invalid("Checkout unavailable"))?;
        let _guard = crate::workflow_board_locks::try_acquire_checkout_dispatch(
            &self.orchestrator,
            &checkout,
        )
        .map_err(|()| invalid("Checkout dispatch already in progress"))?;
        let replayed = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Database unavailable"))?;
            self.validate_release_checks(&conn, id, gate)?;
            checks::observation_committed(&conn, gate)?
        };
        if !replayed {
            self.apply_release_command_guarded(&gate.actor, &gate.session_id, command, &|conn| {
                self.validate_release_checks(conn, id, gate)
            })
            .map_err(|error| invalid(&error.message))?;
        }
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| invalid("Database unavailable"))?;
        self.validate_release_checks(&conn, id, gate)?;
        checks::finish(&conn, id, gate, self.environment_id.as_str(), now_ms())
    }
    fn verify_objective_release_check_endpoints(
        conn: &rusqlite::Connection,
        gate: &ObjectiveReleaseChecks,
        root: &std::path::Path,
    ) -> Result<(), ProductTargetError> {
        let anchor = gate
            .source_identity
            .strip_prefix("commit:")
            .ok_or_else(|| invalid("Exact candidate commit unavailable"))?;
        let source = crate::workflow_board::verify_accepted_commit_source(root, anchor)
            .map_err(|error| invalid(&error.message))?;
        for target in gate.targets.iter().take(gate.cursor + 1) {
            if let Some(receipt)=legion_persistence::product_release_repo::native_check::replay(conn,&target.input,&gate.actor,&gate.session_id)?
                && receipt.phase==legion_contracts::workflow_board::release::ProductReleaseNativeCheckPhase::Completed
            {
                let mut current=target.input.clone();
                current.expected_revision=legion_persistence::product_release_repo::get_release_revision(conn,current.project_id.as_str())?;
                let (check,_)=legion_persistence::product_release_repo::native_check::prepare(conn,&current)?;
                let runner=crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root,&check.argv[0]).map_err(|error|invalid(&error.message))?;
                if receipt.source_digest!=source || receipt.source_digest_after.as_deref()!=Some(&source)
                    || receipt.runner_digest!=runner.digest || receipt.runner_digest_after.as_deref()!=Some(runner.digest.as_str())
                {return Err(invalid("Recorded native Check source or runner endpoint changed"));}
            }
        }
        Ok(())
    }
}
fn invalid(message: &str) -> ProductTargetError {
    ProductTargetError::InvalidInput(message.into())
}
