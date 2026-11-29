use super::{ProjectWorkflowBoardService, conflict, source_root};
use crate::workflow_board_types::{db_lock_err, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReviewDecision as Decision,
    WorkflowBoardCliTitleSourceReviewReceipt as Receipt,
    WorkflowBoardCliTitleSourceRevisionProposal as Proposal,
    WorkflowBoardCliTitleTransitionPreflightInput as Preflight, WorkflowBoardRequestError as Error,
    WorkflowBoardReviewCliTitleSourceRevisionInput as Review,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
impl ProjectWorkflowBoardService {
    pub fn cli_title_source_review_history(
        &self,
        input: &legion_contracts::workflow_board::WorkflowBoardPreviewCliTitleReconciliationInput,
    ) -> Result<legion_contracts::workflow_board::WorkflowBoardCliTitleSourceReviewHistory, Error>
    {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let card = repo::get_card_detail(&conn, input.card_id.as_str())
            .map_err(map_repo_err)?
            .card;
        if card.project_id != input.project_id.as_str() {
            return Err(conflict("Source review history project mismatch"));
        }
        repo::cli_source_revision::history(&conn, input.card_id.as_str()).map_err(map_repo_err)
    }

    pub fn propose_cli_title_source_revision(
        &self,
        input: &Preflight,
        proposal_id: &str,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Proposal, Error> {
        let proof = self.preflight_cli_title_transition(input)?;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let mut proposal = Proposal {
            schema_version: "selectedSpecTitle/v1".into(),
            proposal_id: proposal_id.into(),
            expected_source_epoch: repo::cli_source_revision::current_ref(
                &conn,
                input.card_id.as_str(),
            )
            .map_err(map_repo_err)?
            .map(|r| r.epoch_id),
            proof,
            proposal_digest: String::new(),
        };
        proposal.proposal_digest =
            repo::cli_source_revision::proposal_digest(&proposal).map_err(map_repo_err)?;
        if proposal.proof.status
            == legion_contracts::workflow_board::WorkflowBoardCliTitleTransitionProofStatus::Blocked
        {
            repo::cli_source_reconciliation::require_authority(
                &conn,
                actor,
                &crate::outbox_state::utc_now_iso(),
            )
            .map_err(map_repo_err)?;
            if proposal_id.is_empty() || proposal_id.len() > 128 {
                return Err(conflict("Invalid source preview identity"));
            }
            return Ok(proposal);
        }
        repo::cli_source_revision::propose(
            &conn,
            &proposal,
            actor,
            &crate::outbox_state::utc_now_iso(),
        )
        .map_err(map_repo_err)?;
        Ok(proposal)
    }
    pub async fn review_cli_title_source_revision(
        &self,
        input: &Review,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        let subject = &input.proposal.proof.receipt.subject;
        let card = crate::workflow_board_fs::validate_safe_card_id(subject.card_id.as_str())?;
        let _guard =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card).await;
        let root = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            repo::cli_source_reconciliation::require_authority(
                &conn,
                actor,
                &crate::outbox_state::utc_now_iso(),
            )
            .map_err(map_repo_err)?;
            let current = repo::get_card_detail(&conn, card)
                .map_err(map_repo_err)?
                .card;
            if current.project_id != subject.project_id.as_str()
                || current.archived_at.is_some()
                || current.status == "completed"
            {
                return Err(conflict("Source review project or card is inactive"));
            }
            let root = source_root(&conn, subject.project_id.as_str())?;
            if let Some(receipt) =
                repo::cli_source_revision::replay(&conn, input, actor).map_err(map_repo_err)?
            {
                if input.decision == Decision::Accept {
                    crate::workflow_board_cli_source_guard::require_current(&conn, card, &root)?;
                }
                return Ok(receipt);
            }
            repo::cli_source_revision::require_subject(&conn, &input.proposal)
                .map_err(map_repo_err)?;
            root
        };
        let import = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            repo::get_cli_import_by_card(&conn, card)
                .map_err(map_repo_err)?
                .ok_or_else(|| conflict("CLI origin missing"))?
        };
        let claim = source_claim(input, &root, &import.source_cli_dir)?;
        if input.decision == Decision::Accept {
            let fresh = self.preflight_cli_title_transition_claimed(
                &Preflight {
                    project_id: subject.project_id.clone(),
                    card_id: subject.card_id.clone(),
                    reconciliation_command_id: input.proposal.proof.receipt.command_id.clone(),
                },
                claim.as_ref(),
            )?;
            if fresh != input.proposal.proof {
                return Err(conflict(
                    "Source revision proof changed before explicit review",
                ));
            }
        }
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let result = repo::cli_source_revision::review(
            &conn,
            input,
            actor,
            &crate::outbox_state::utc_now_iso(),
            || {
                let claim = claim.as_ref().ok_or_else(|| {
                    repo::WorkflowBoardRepoError::PreconditionFailed(
                        "Source claim unavailable".into(),
                    )
                })?;
                super::require_source(&root, &import, claim, subject).map_err(|error| {
                    repo::WorkflowBoardRepoError::PreconditionFailed(error.message)
                })
            },
        )
        .map_err(map_repo_err)?;
        self.notify_project_change(subject.project_id.as_str());
        Ok(result)
    }
}

fn source_claim(
    input: &Review,
    root: &std::path::Path,
    relative: &str,
) -> Result<Option<crate::workflow_board_cli_locks::CliSourceClaim>, Error> {
    if input.decision != Decision::Accept {
        return Ok(None);
    }
    let (_, directory) = crate::workflow_board_cli_scan::resolve_cli_root(root, Some(relative))?;
    crate::workflow_board_cli_locks::CliSourceClaim::acquire(&directory).map(Some)
}
