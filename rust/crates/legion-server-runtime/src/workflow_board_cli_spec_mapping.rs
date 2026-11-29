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
    cli_adoption_receipts::Receipt,
    cli_adoption_spec_mapping::{ConfirmSpecMappingInput, confirm},
    decision_delegation::DecisionPrincipal,
};
impl ProjectWorkflowBoardService {
    pub async fn confirm_cli_spec_mapping(
        &self,
        input: &ConfirmSpecMappingInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        self.confirm_cli_spec_mapping_scoped(input, actor, None)
            .await
    }

    pub async fn confirm_cli_spec_mapping_for_project(
        &self,
        input: &ConfirmSpecMappingInput,
        actor: DecisionPrincipal<'_>,
        project: &legion_contracts::ids::ProjectId,
    ) -> Result<Receipt, Error> {
        self.confirm_cli_spec_mapping_scoped(input, actor, Some(project))
            .await
    }

    async fn confirm_cli_spec_mapping_scoped(
        &self,
        input: &ConfirmSpecMappingInput,
        actor: DecisionPrincipal<'_>,
        project: Option<&legion_contracts::ids::ProjectId>,
    ) -> Result<Receipt, Error> {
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
        .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?
        {
            return Err(Error::new(
                Code::ContractConflict,
                "Spec mapping requires a current authenticated human operate grant",
            ));
        }
        require_mapping_project(&conn, card, project)?;
        let now = crate::outbox_state::utc_now_iso();
        let reconciled =
            crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card, &now)?;
        let detail = repo::get_card_detail(&conn, card).map_err(map_repo_err)?;
        if reconciled {
            self.notify_project_change(&detail.card.project_id);
        }
        let expected = u64::try_from(input.expected_revision).map_err(|_| {
            Error::new(Code::InvalidInput, "Spec mapping revision must be positive")
        })?;
        crate::workflow_board_types::check_revision(card, detail.card.revision, expected)?;
        if detail.card.spec_digest.as_deref() != Some(input.expected_spec_digest.as_str()) {
            return Err(Error::new(
                Code::DigestMismatch,
                "Spec mapping subject digest changed before confirmation",
            ));
        }
        crate::workflow_board_recovery::ensure_disk_spec_matches(
            &conn,
            card,
            &input.expected_spec_digest,
            &now,
        )?;
        let root = crate::workflow_board_fs::resolve_card_workspace_root(&conn, &detail.card)?;
        crate::workflow_board_cli_source_guard::require_current(&conn, card, &root)?;
        crate::workflow_board_preparation::require_spec_ready(&conn, &root, &detail.card)?;
        let receipt =
            crate::workflow_board_cli_source_guard::with_current(&conn, card, &root, |tx| {
                crate::workflow_board_cli_component_assurance::require_current_asset(
                    tx,
                    self.component_asset_catalog_path(),
                    card,
                )?;
                confirm(tx, input, actor, &now).map_err(map_repo_err)
            })?;
        self.notify_project_change(&detail.card.project_id);
        Ok(receipt)
    }
}

pub(crate) fn require_mapping_project(
    conn: &rusqlite::Connection,
    card: &str,
    project: Option<&legion_contracts::ids::ProjectId>,
) -> Result<(), Error> {
    if let Some(project) = project {
        let detail = repo::get_card_detail(conn, card).map_err(map_repo_err)?;
        if project.as_str() != detail.card.project_id {
            return Err(Error::new(
                Code::ContractConflict,
                "Mapping card belongs to another project",
            ));
        }
    }
    Ok(())
}
