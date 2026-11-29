use super::super::git_integration::integration_ref::observe_claim_target;
use super::{Phase, Result, invalid, journal, require_grants, store_error};
use crate::{ProjectWorkflowBoardService, workflow_board_locks::try_acquire_checkout_dispatch};
use legion_contracts::workflow_board::{
    ProductIntegrationRefObservation as Observation, ProductIntegrationRefReconcileInput as Input,
    ProductIntegrationRefRecovery as Recovery, ProductIntegrationRefRecoveryInput as RecoveryInput,
    ProductIntegrationRefSettlement as Settlement,
};
use legion_persistence::worktree_lookup::normalize_project_path_for_comparison;

const MAX_RECOVERY_CLAIMS: usize = 20;

impl ProjectWorkflowBoardService {
    pub fn integration_ref_recovery(&self, input: &RecoveryInput) -> Result<Recovery> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| invalid("Integration ref recovery state unavailable"))?;
        let project = input.project_id.as_str();
        let claims = journal::unresolved(&conn, project).map_err(|error| store_error(&error))?;
        let recently_reconciled =
            journal::recently_reconciled(&conn, project).map_err(|error| store_error(&error))?;
        let integration_ref_history =
            legion_persistence::product_release_repo::integration_ref_history::historical(
                &conn, project,
            )
            .map_err(|error| store_error(&error))?;
        Ok(Recovery {
            truncated: claims.len() > MAX_RECOVERY_CLAIMS,
            unresolved: claims
                .into_iter()
                .take(MAX_RECOVERY_CLAIMS)
                .map(|pending| pending.receipt().clone())
                .collect(),
            recently_reconciled,
            integration_ref_history,
        })
    }

    pub async fn reconcile_integration_ref(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
    ) -> Result<Settlement> {
        let board = self.clone();
        let input = input.clone();
        let actor = actor.to_owned();
        let session = session.to_owned();
        tokio::task::spawn_blocking(move || {
            board.observe_integration_claim(&input, &actor, &session)
        })
        .await
        .map_err(|_| invalid("Integration recovery did not confirm an outcome"))?
    }

    fn observe_integration_claim(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
    ) -> Result<Settlement> {
        let project = input.project_id.as_str();
        let pending = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Integration ref recovery state unavailable"))?;
            require_grants(&conn, actor, session)?;
            journal::pending_for_project(&conn, project, &input.claim_id)
                .map_err(|error| store_error(&error))?
                .ok_or_else(|| invalid("Integration claim is unavailable for this project"))?
        };
        let receipt = pending.receipt();
        if !matches!(receipt.phase, Phase::Claimed | Phase::InDoubt)
            || receipt.receipt_digest != input.expected_receipt_digest
        {
            return Err(invalid(
                "Integration claim changed. Refresh its recovery state.",
            ));
        }
        let unavailable = || Settlement {
            receipt: receipt.clone(),
            observation: Observation::Unavailable,
            observed_commit: None,
        };
        let Some(root) = pending.canonical_root() else {
            return Ok(unavailable());
        };
        let Some(root_text) = root.to_str() else {
            return Ok(unavailable());
        };
        let checkout = normalize_project_path_for_comparison(root_text);
        let _checkout = try_acquire_checkout_dispatch(self.orchestrator_ref(), &checkout)
            .map_err(|()| invalid("A native operation still owns the integration checkout"))?;
        let observed = observe_claim_target(root, project, &receipt.subject);
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| invalid("Integration ref recovery state unavailable"))?;
        require_grants(&conn, actor, session)?;
        let (observation, observed_commit) = match observed {
            Ok(Some(observed)) if observed == receipt.subject.desired_commit => {
                (Observation::Desired, Some(observed))
            }
            Ok(Some(observed)) => (Observation::Different, Some(observed)),
            Ok(None) => (Observation::Missing, None),
            Err(_) => (Observation::Unavailable, None),
        };
        if observation != Observation::Desired {
            let latest = journal::get_for_project(&conn, project, &input.claim_id)
                .map_err(|error| store_error(&error))?;
            if latest.as_ref() != Some(receipt) {
                return Err(invalid(
                    "Integration claim changed. Refresh its recovery state.",
                ));
            }
            return Ok(Settlement {
                receipt: receipt.clone(),
                observation,
                observed_commit,
            });
        }
        let settled = journal::reconcile_observed(
            &conn,
            &journal::ReconcileInput {
                project_id: project,
                claim_id: &input.claim_id,
                expected_receipt_digest: &input.expected_receipt_digest,
                observed_commit: &receipt.subject.desired_commit,
                actor,
                session,
                now_ms: crate::http_auth::now_unix_ms(),
                now: &crate::outbox_state::utc_now_iso(),
            },
        )
        .map_err(|error| store_error(&error))?;
        drop(conn);
        self.notify_project_change(project);
        Ok(Settlement {
            receipt: settled,
            observation,
            observed_commit,
        })
    }
}
