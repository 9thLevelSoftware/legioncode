use std::collections::BTreeSet;

use legion_contracts::workflow_board::objective::{ExecutionObjective, ObjectiveAcceptedChange};
use legion_persistence::{
    execution_objective_repo::ship,
    product_target_repo::ProductTargetError,
    workflow_board_repo::{
        get_card_detail, product_governance::validate_current_plan_product_governance,
    },
};
use rusqlite::Connection;

use super::{ProjectWorkflowBoardService, checkout_binding, now_ms};
use crate::{
    workflow_board_execute_admission::{
        checkout_has_active_writer_excluding_key, checkout_identity,
    },
    workflow_board_fs::resolve_card_workspace_root,
    workflow_board_locks::try_acquire_checkout_dispatch,
    workflow_board_snapshot::card_product_snapshot_digest,
};

impl ProjectWorkflowBoardService {
    pub(super) async fn settle_objective_ship(&self, id: &str) {
        let _worker = self.objective_worker.lock().await;
        let project = {
            let Ok(conn) = self.orchestrator.sink().db().lock() else {
                return;
            };
            ship::settle(
                &conn,
                id,
                self.environment_id.as_str(),
                now_ms(),
                |conn, objective, changes| {
                    self.verify_objective_acceptances(conn, objective, changes)
                },
            )
            .ok()
            .flatten()
        };
        if let Some(project) = project {
            self.notify_project(&project);
        }
    }

    pub(super) fn verify_objective_acceptances(
        &self,
        conn: &Connection,
        objective: &ExecutionObjective,
        changes: &[ObjectiveAcceptedChange],
    ) -> Result<(), ProductTargetError> {
        self.verify_objective_acceptances_with_held_checkout(conn, objective, changes, None)
    }
    pub(super) fn verify_objective_acceptances_with_held_checkout(
        &self,
        conn: &Connection,
        objective: &ExecutionObjective,
        changes: &[ObjectiveAcceptedChange],
        held_checkout: Option<&str>,
    ) -> Result<(), ProductTargetError> {
        if let Some(gate) = &objective.verification {
            let receipt = super::verification::verify(&self.orchestrator, conn, objective, gate)?;
            if gate.receipt_id.as_ref() != Some(&receipt) {
                return Err(invalid(
                    "The objective's exact verification receipt changed. Authorize continuation against current evidence.",
                ));
            }
        }
        let mut held_checkouts = BTreeSet::new();
        let mut checkout_guards = Vec::new();
        for change in changes {
            validate_current_plan_product_governance(conn, &change.card_id)?;
            let binding = checkout_binding(conn, &change.card_id)?;
            if objective.checkout_bindings.get(&change.card_id) != Some(&binding) {
                return Err(invalid(
                    "An acceptance checkout changed. Authorize a new objective.",
                ));
            }
            let detail = get_card_detail(conn, &change.card_id)?;
            let root = resolve_card_workspace_root(conn, &detail.card)
                .map_err(|error| invalid(error.message))?;
            let checkout = root
                .to_str()
                .and_then(checkout_identity)
                .ok_or_else(|| invalid("An acceptance checkout is unavailable."))?;
            if held_checkout != Some(checkout.as_str()) && held_checkouts.insert(checkout.clone()) {
                checkout_guards.push(
                    try_acquire_checkout_dispatch(&self.orchestrator, &checkout).map_err(|()| {
                        invalid("Checkout dispatch is in progress. Resume after it settles.")
                    })?,
                );
                if checkout_has_active_writer_excluding_key(conn, &checkout, None)
                    .map_err(|error| invalid(error.message))?
                {
                    return Err(invalid(
                        "An acceptance checkout still has a queued or active writer. Resume after it settles.",
                    ));
                }
            }
            if card_product_snapshot_digest(conn, &change.card_id, &root)
                .map_err(|error| invalid(error.message))?
                != change.snapshot_digest
            {
                return Err(invalid(format!(
                    "Source changed after accepting card {}. Recheck and accept the current change in Ship.",
                    change.card_id
                )));
            }
        }
        super::review::validate_completed_reviews(conn, objective)
            .map_err(|error| invalid(error.message))
    }
}

fn invalid(message: impl Into<String>) -> ProductTargetError {
    ProductTargetError::InvalidInput(message.into())
}
