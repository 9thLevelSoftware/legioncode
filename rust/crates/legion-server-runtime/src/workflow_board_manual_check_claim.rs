use std::sync::OnceLock;

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::{
    get_card_planning_detail, method_catalog, planned_check_claims, product_governance,
};
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_check_process::{CheckLifecycle, CheckSpawnObservation};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

static HOST_EPOCH: OnceLock<String> = OnceLock::new();

pub(crate) struct ManualCheck<'a> {
    pub(crate) orchestrator: &'a Orchestrator,
    pub(crate) card_id: &'a str,
    pub(crate) check_id: &'a str,
    pub(crate) receipt_id: &'a str,
    pub(crate) checkout: &'a str,
    pub(crate) card_revision: i64,
    pub(crate) snapshot: &'a str,
    pub(crate) source: &'a str,
}

impl ManualCheck<'_> {
    pub(crate) fn claim(
        &self,
        argv: &[String],
        runner_digest: &str,
    ) -> Result<planned_check_claims::Claim, WorkflowBoardRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let detail = get_card_planning_detail(&conn, self.card_id).map_err(map_repo_err)?;
        let card = &detail.card_detail.card;
        if card.revision != self.card_revision {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::RevisionConflict,
                "The card changed before the planned Check could start.",
            ));
        }
        product_governance::validate_current_plan_product_governance(&conn, self.card_id)
            .map_err(map_repo_err)?;
        method_catalog::validate_check_selection(&conn, self.card_id, self.check_id)
            .map_err(map_repo_err)?;
        let plan_approval_id = detail
            .card_detail
            .approvals
            .iter()
            .filter(|approval| approval.gate == "plan" && approval.status == "valid")
            .max_by_key(|approval| approval.revision)
            .map(|approval| approval.id.clone());
        let argv = serde_json::to_vec(argv).map_err(|error| internal(error.to_string()))?;
        let subject = planned_check_claims::Subject {
            project_id: card.project_id.clone(),
            card_id: self.card_id.into(),
            check_id: self.check_id.into(),
            receipt_id: self.receipt_id.into(),
            checkout_digest: legion_workflows::sha256_prefixed(self.checkout.as_bytes()),
            card_revision: self.card_revision,
            plan_approval_id,
            plan_digest: card.plan_digest.clone(),
            spec_digest: card.spec_digest.clone(),
            argv_digest: legion_workflows::sha256_prefixed(&argv),
            source_snapshot_digest: self.snapshot.into(),
            source_inputs_digest: self.source.into(),
            runner_digest: runner_digest.into(),
        };
        let epoch = HOST_EPOCH.get_or_init(|| format!("check-host-{}", Uuid::new_v4().simple()));
        match planned_check_claims::claim(&conn, self.receipt_id, &subject, epoch, &utc_now_iso())
            .map_err(map_repo_err)?
        {
            planned_check_claims::Admission::New(claim) => Ok(claim),
            planned_check_claims::Admission::Replay(_) => Err(uncertain()),
        }
    }

    pub(crate) fn settle(
        &self,
        claim: &planned_check_claims::Claim,
        lifecycle: &CheckLifecycle,
    ) -> Result<(), WorkflowBoardRequestError> {
        let (state, note) = observed_settlement(lifecycle)?;
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        planned_check_claims::settle(&conn, claim, state, note, &utc_now_iso())
            .map(|_| ())
            .map_err(map_repo_err)
    }
    pub(crate) fn reject_before_spawn(
        &self,
        claim: &planned_check_claims::Claim,
    ) -> Result<(), WorkflowBoardRequestError> {
        if claim.record().subject.card_id != self.card_id
            || claim.record().subject.check_id != self.check_id
            || claim.record().subject.receipt_id != self.receipt_id
        {
            return Err(uncertain());
        }
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        planned_check_claims::settle(
            &conn,
            claim,
            planned_check_claims::EndState::NeverStarted,
            "Native pre-spawn scope revalidation refused before process creation",
            &utc_now_iso(),
        )
        .map(|_| ())
        .map_err(map_repo_err)
    }
    pub(crate) fn settle_in(
        &self,
        conn: &rusqlite::Connection,
        claim: &planned_check_claims::Claim,
        lifecycle: &CheckLifecycle,
    ) -> Result<(), WorkflowBoardRequestError> {
        if claim.record().subject.card_id != self.card_id
            || claim.record().subject.check_id != self.check_id
            || claim.record().subject.receipt_id != self.receipt_id
        {
            return Err(uncertain());
        }
        let (state, note) = observed_settlement(lifecycle)?;
        planned_check_claims::settle(conn, claim, state, note, &utc_now_iso())
            .map(|_| ())
            .map_err(map_repo_err)
    }
}

fn uncertain() -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "The native host could not confirm that this planned Check stopped. The original checkout is quarantined. Continue in an independently verified checkout.",
    )
}

pub(crate) fn confirm_ended(lifecycle: &CheckLifecycle) -> Result<(), WorkflowBoardRequestError> {
    if observed_settlement(lifecycle)?.0 != planned_check_claims::EndState::Ended {
        return Err(uncertain());
    }
    Ok(())
}
fn observed_settlement(
    lifecycle: &CheckLifecycle,
) -> Result<(planned_check_claims::EndState, &'static str), WorkflowBoardRequestError> {
    let observed = lifecycle.snapshot().map_err(|_| uncertain())?;
    if !observed.completion_proven() {
        return Err(uncertain());
    }
    let (state, note) = if observed.spawn == CheckSpawnObservation::NeverSpawned {
        (
            planned_check_claims::EndState::NeverStarted,
            "Process setup stopped before spawn",
        )
    } else {
        (
            planned_check_claims::EndState::Ended,
            "Direct Check process was reaped and the owned boundary was empty",
        )
    };
    Ok((state, note))
}
