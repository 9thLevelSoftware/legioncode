use legion_contracts::workflow_board::WorkflowBoardRequestError;
use legion_contracts::workflow_board::objective::{
    ExecutionObjectiveStatus, ObjectiveCheckDispatchClaim,
};
use legion_persistence::execution_objective_repo::{
    self as repo,
    verification::{claim_automatic_dispatch, validate_automatic_dispatch},
};
use legion_persistence::workflow_board_repo::{
    get_card_detail, product_governance::validate_current_plan_product_governance,
};

use super::{ProjectWorkflowBoardService, checkout_binding, now_ms};
use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_checks::{prepare_planned_check_run, run_prepared_check};
use crate::workflow_board_execute_admission::{checkout_has_active_writer, checkout_identity};
use crate::workflow_board_locks::{
    acquire_card_lock, acquire_checkout_dispatch, acquire_project_dispatch,
};
use crate::workflow_board_snapshot::capture_check_source_inputs;
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

impl ProjectWorkflowBoardService {
    pub(super) async fn dispatch_automatic_verification(&self, id: &str) {
        let result = self.run_automatic_verification(id).await;
        if let Err(error) = result
            && let Ok(conn) = self.orchestrator.sink().db().lock()
            && let Ok(before) = repo::get_objective(&conn, id)
        {
            let _ = repo::block_objective(&conn, id, &error.message);
            self.notify_project(&before.project_id);
        }
    }

    async fn run_automatic_verification(&self, id: &str) -> Result<(), WorkflowBoardRequestError> {
        let Some(objective) = automatic_candidate(self, id)? else {
            return Ok(());
        };
        let gate = objective
            .verification
            .as_ref()
            .ok_or_else(|| internal("Missing verification"))?;
        let _card = acquire_card_lock(&self.orchestrator, &gate.card_id).await;
        let Some(current) = automatic_candidate(self, id)? else {
            return Ok(());
        };
        if current != objective {
            return Ok(());
        }
        let project = acquire_project_dispatch(&self.orchestrator, &objective.project_id).await;
        let prepared = prepare_planned_check_run(
            &self.orchestrator,
            &gate.card_id,
            &gate.check_id,
            None,
            &crate::outbox_state::utc_now_iso(),
            &|project| self.notify_project(project),
        )?;
        if prepared.immutable_candidate.is_some() {
            return Err(internal(
                "Immutable candidate Checks currently require explicit manual execution",
            ));
        }
        let checkout = prepared
            .ws_root
            .to_str()
            .and_then(checkout_identity)
            .ok_or_else(|| internal("Automatic verification checkout is unavailable"))?;
        let checkout_guard = acquire_checkout_dispatch(&self.orchestrator, &checkout).await;
        let source = capture_check_source_inputs(&prepared.ws_root)?;
        let identity = CheckLaunchIdentity::capture(&prepared.ws_root, &prepared.argv[0])?;
        let claim = ObjectiveCheckDispatchClaim {
            receipt_id: format!("rcpt-{}", uuid::Uuid::new_v4().simple()),
            snapshot_digest: prepared.prepared_snapshot.clone(),
            source_digest: source,
            runner_digest: identity.digest.clone(),
        };
        {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            validate_checkout(&conn, &objective, &gate.card_id, &checkout)?;
            claim_automatic_dispatch(
                &conn,
                id,
                self.environment_id.as_str(),
                now_ms(),
                claim.clone(),
            )
            .map_err(|error| internal(error.to_string()))?;
        }
        drop(project);
        self.notify_project(&objective.project_id);
        let validate = |conn: &rusqlite::Connection| {
            let current =
                validate_automatic_dispatch(conn, id, self.environment_id.as_str(), now_ms())
                    .map_err(|error| internal(error.to_string()))?;
            if current
                .verification
                .as_ref()
                .and_then(|gate| gate.dispatch_claim.as_ref())
                != Some(&claim)
            {
                return Err(internal("Automatic verification claim changed"));
            }
            validate_checkout(conn, &current, &gate.card_id, &checkout)
        };
        let result = run_prepared_check(
            &self.orchestrator,
            &gate.card_id,
            &gate.check_id,
            prepared,
            &claim.receipt_id,
            Some(&identity),
            Some(&claim.source_digest),
            validate,
            |project| self.notify_project(project),
        )
        .await;
        drop(checkout_guard);
        result?;
        self.settle_automatic_verification(id)?;
        self.notify_project(&objective.project_id);
        Ok(())
    }
    fn settle_automatic_verification(&self, id: &str) -> Result<(), WorkflowBoardRequestError> {
        {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            repo::prepare_dispatch_with_verification(
                &conn,
                id,
                self.environment_id.as_str(),
                now_ms(),
                |conn, objective, gate| {
                    super::verification::verify(&self.orchestrator, conn, objective, gate)
                },
            )
            .map_err(|error| internal(error.to_string()))?;
        }
        Ok(())
    }
}

fn validate_checkout(
    conn: &rusqlite::Connection,
    objective: &legion_contracts::workflow_board::objective::ExecutionObjective,
    card_id: &str,
    checkout: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let actual = checkout_binding(conn, card_id).map_err(|error| internal(error.to_string()))?;
    if objective.checkout_bindings.get(card_id) != Some(&actual) {
        return Err(internal(
            "Automatic verification checkout or branch changed",
        ));
    }
    let card = get_card_detail(conn, card_id).map_err(map_repo_err)?.card;
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, &card)?;
    if root.to_str().and_then(checkout_identity).as_deref() != Some(checkout) {
        return Err(internal("Automatic verification checkout changed"));
    }
    validate_current_plan_product_governance(conn, card_id).map_err(map_repo_err)?;
    if checkout_has_active_writer(conn, checkout)? {
        return Err(internal(
            "A checkout writer is queued or active; inspect before continuing",
        ));
    }
    Ok(())
}

fn automatic_candidate(
    service: &ProjectWorkflowBoardService,
    id: &str,
) -> Result<
    Option<legion_contracts::workflow_board::objective::ExecutionObjective>,
    WorkflowBoardRequestError,
> {
    let conn = service
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    Ok(repo::get_objective(&conn, id).ok().filter(|objective| {
        objective.status == ExecutionObjectiveStatus::Running
            && objective
                .verification
                .as_ref()
                .is_some_and(|gate| gate.automatic == Some(true) && gate.dispatch_claim.is_none())
            && validate_automatic_dispatch(&conn, id, service.environment_id.as_str(), now_ms())
                .is_ok()
    }))
}
