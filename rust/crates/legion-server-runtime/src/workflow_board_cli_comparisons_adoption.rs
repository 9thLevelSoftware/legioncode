use crate::{
    ProjectWorkflowBoardService,
    workflow_board_types::{db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliDecisionAdoptionPreview as Preview, WorkflowBoardExploreStepResult as Output,
    WorkflowBoardRequestError as Error, WorkflowBoardSelectCliComparisonOptionInput as Input,
};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_adoption_comparison_mapping as mapping,
    decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;

impl ProjectWorkflowBoardService {
    pub async fn select_cli_comparison_option(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Output, Error> {
        {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            crate::workflow_board_cli_spec_mapping::require_mapping_project(
                &conn,
                input.card_id.as_str(),
                Some(&input.project_id),
            )?;
            crate::workflow_board_approvals::require_approval_session(
                &conn,
                actor.subject,
                Some(actor.session),
            )?;
        }
        crate::workflow_board_explore_challenge::explore_with_comparison(
            self.orchestrator_ref(),
            input,
            actor,
            |project| self.notify_project_change(project),
        )
        .await
    }
}

pub(crate) fn populate(conn: &Connection, preview: &mut Preview) -> Result<(), Error> {
    preview.comparisons =
        mapping::source_comparisons(conn, preview.card_id.as_str()).map_err(map_repo_err)?;
    if preview.comparisons.is_empty() {
        return Ok(());
    }
    match mapping::current_mapping(conn, preview.card_id.as_str()) {
        Ok((hash, _, _)) => {
            preview.comparison_mapping_digest = Some(hash);
            match mapping::current_selections(conn, preview.card_id.as_str()) {
                Ok(selections) => preview.comparison_selections = selections,
                Err(repo::WorkflowBoardRepoError::PreconditionFailed(_)) => {}
                Err(error) => return Err(map_repo_err(error)),
            }
        }
        Err(repo::WorkflowBoardRepoError::PreconditionFailed(_)) => {}
        Err(error) => return Err(map_repo_err(error)),
    }
    Ok(())
}
