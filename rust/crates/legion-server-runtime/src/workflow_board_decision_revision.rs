use super::ProjectWorkflowBoardService;
use crate::{
    outbox_state::utc_now_iso,
    workflow_board_types::{db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardDecisionRevisionHistory as History,
    WorkflowBoardDecisionRevisionHistoryInput as HistoryInput,
    WorkflowBoardPreviewDecisionRevisionInput as PreviewInput,
    WorkflowBoardProposeDecisionRevisionInput as ProposeInput, WorkflowBoardRequestError as Error,
    WorkflowBoardSettleDecisionRevisionInput as SettleInput,
    WorkflowDecisionRevisionReceipt as Receipt, WorkflowDecisionRevisionSubject as Subject,
};
use legion_persistence::workflow_board_repo::{
    decision_delegation::DecisionPrincipal, decision_revision as repo,
};

impl ProjectWorkflowBoardService {
    pub fn preview_decision_revision(&self, input: &PreviewInput) -> Result<Subject, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        repo::preview(&conn, input).map_err(map_repo_err)
    }
    pub fn propose_decision_revision(
        &self,
        input: &ProposeInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        repo::propose(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)
    }
    pub fn withdraw_decision_revision(
        &self,
        input: &SettleInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        repo::withdraw(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)
    }
    pub fn decision_revision_history(&self, input: &HistoryInput) -> Result<History, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        repo::history(&conn, input).map_err(map_repo_err)
    }
    pub async fn accept_decision_revision(
        &self,
        input: &SettleInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            if let Some(receipt) = repo::replay_acceptance(&conn, input, actor, &utc_now_iso())
                .map_err(map_repo_err)?
            {
                return Ok(receipt);
            }
        }
        let result = crate::workflow_board_explore_challenge::explore_with_decision_revision(
            self.orchestrator_ref(),
            input,
            actor,
            |p| self.notify_project(p),
        )
        .await;
        result?;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        if let Some(receipt) =
            repo::replay_acceptance(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)?
        {
            return Ok(receipt);
        }
        Err(crate::workflow_board_types::internal(
            "Decision revision settlement missing after journal commit",
        ))
    }
}
