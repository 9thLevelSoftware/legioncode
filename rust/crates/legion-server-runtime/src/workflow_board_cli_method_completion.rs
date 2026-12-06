use crate::{
    ProjectWorkflowBoardService,
    workflow_board_types::{db_lock_err, map_repo_err},
};
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code},
};
use legion_persistence::workflow_board_repo::{
    self as repo,
    cli_adoption_method_completion::{CompleteMethodsInput, CompletionReceipt, complete},
    decision_delegation::DecisionPrincipal,
};
impl ProjectWorkflowBoardService {
    pub async fn complete_cli_method_catalog(
        &self,
        input: &CompleteMethodsInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<CompletionReceipt, Error> {
        self.complete_cli_method_catalog_scoped(input, actor, None)
            .await
    }
    pub async fn complete_cli_method_catalog_for_project(
        &self,
        input: &CompleteMethodsInput,
        actor: DecisionPrincipal<'_>,
        project: &legion_contracts::ids::ProjectId,
    ) -> Result<legion_contracts::workflow_board::WorkflowBoardCliMethodCompletionResult, Error>
    {
        let receipt = self
            .complete_cli_method_catalog_scoped(input, actor, Some(project))
            .await?;
        public_result(project, receipt)
    }
    async fn complete_cli_method_catalog_scoped(
        &self,
        input: &CompleteMethodsInput,
        actor: DecisionPrincipal<'_>,
        project: Option<&legion_contracts::ids::ProjectId>,
    ) -> Result<CompletionReceipt, Error> {
        let card = crate::workflow_board_fs::validate_safe_card_id(&input.card_id)?;
        let _guard =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card).await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        if !legion_persistence::auth_records::active_human_session_grants(
            &conn,
            actor.subject,
            actor.session,
            EnvironmentScope::OrchestrationOperate,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?
        {
            return Err(Error::new(
                Code::ContractConflict,
                "Plan mapping requires a current authenticated human operate grant",
            ));
        }
        crate::workflow_board_cli_spec_mapping::require_mapping_project(&conn, card, project)?;
        let now = crate::outbox_state::utc_now_iso();
        let changed =
            crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card, &now)?;
        let planning = repo::get_card_planning_detail(&conn, card).map_err(map_repo_err)?;
        if changed {
            self.notify_project_change(&planning.card_detail.card.project_id);
        }
        let expected = u64::try_from(input.expected_revision).map_err(|_| {
            Error::new(Code::InvalidInput, "Plan mapping revision must be positive")
        })?;
        crate::workflow_board_types::check_revision(
            card,
            planning.card_detail.card.revision,
            expected,
        )?;
        if planning.card_detail.card.plan_digest.as_deref()
            != Some(input.expected_plan_digest.as_str())
        {
            return Err(Error::new(
                Code::DigestMismatch,
                "Expected native Plan digest changed",
            ));
        }
        let root = crate::workflow_board_fs::resolve_card_workspace_root(
            &conn,
            &planning.card_detail.card,
        )?;
        let directory = crate::workflow_board_fs::ensure_confined_card_dir(&root, card)?;
        crate::workflow_board_plan::verify_plan_artifacts_on_disk(&directory, card, &planning)?;
        crate::workflow_board_preparation::require_plan_ready(
            &conn,
            &root,
            &planning.card_detail.card,
        )?;
        let receipt =
            crate::workflow_board_cli_source_guard::with_current(&conn, card, &root, |tx| {
                crate::workflow_board_cli_spec_mapping::require_mapping_project(tx, card, project)?;
                complete(tx, input, actor, &now).map_err(map_repo_err)
            })?;
        self.notify_project_change(&planning.card_detail.card.project_id);
        Ok(receipt)
    }
}

pub(crate) fn public_result(
    project: &legion_contracts::ids::ProjectId,
    receipt: CompletionReceipt,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliMethodCompletionResult, Error> {
    Ok(
        legion_contracts::workflow_board::WorkflowBoardCliMethodCompletionResult {
            receipt_id: receipt.input.receipt_id,
            receipt_digest: receipt.digest,
            project_id: project.clone(),
            card_id: legion_contracts::ids::WorkflowCardId::new(&receipt.input.card_id)
                .map_err(|e| Error::new(Code::InternalError, e.to_string()))?,
            card_revision: u64::try_from(receipt.input.expected_revision).map_err(|_| {
                Error::new(Code::InternalError, "Method completion revision is invalid")
            })?,
            plan_digest: receipt.input.expected_plan_digest,
            manifest_digest: receipt.input.expected_manifest_digest,
            catalog_digest: receipt.input.expected_catalog_digest,
            historical_digest: receipt.input.expected_historical_digest,
            spec_receipt_id: receipt.spec_receipt_id,
            spec_receipt_digest: receipt.spec_receipt_digest,
            predecessor_receipt_id: receipt.input.predecessor_receipt_id,
            recorded_by: receipt.recorded_by,
            recorded_at: receipt.recorded_at,
        },
    )
}
