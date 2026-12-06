//! Authenticated design authoring within the native workflow authority.

#[path = "workflow_board_design_sources.rs"]
mod sources;

use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{
    ProductDesignCommandInput, ProductDesignInspectSourcesInput, ProductDesignInspectSourcesResult,
    ProductDesignSnapshot,
};
use legion_contracts::workflow_board::product::{
    ProductTargetErrorCode as Code, ProductTargetRequestError,
};
use legion_persistence::product_design_repo::{
    apply_design_command_with_source_validation, get_design,
};

use super::ProjectWorkflowBoardService;

impl ProjectWorkflowBoardService {
    pub fn inspect_design_sources(
        &self,
        input: &ProductDesignInspectSourcesInput,
    ) -> Result<ProductDesignInspectSourcesResult, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        let (sources, limitation) = if let Some(id) = &input.card_id {
            let root = sources::card_workspace_root(&conn, &input.project_id, id)?;
            drop(conn);
            let captured = sources::inspect_preparation(&root, &input.paths)
                .map_err(super::product::map_error)?;
            (
                captured,
                "The card's selected checkout supplied these file digests. Native preparation validates the selected files again at approval.",
            )
        } else {
            let root = sources::workspace_root(&conn, &input.project_id)?;
            drop(conn);
            let captured =
                sources::inspect(&root, &input.paths).map_err(super::product::map_error)?;
            (
                captured,
                "Point-in-time source review basis only; not runtime proof or a requirement to freeze later implementation. Source files are rechecked when saving, submitting, reviewing, and accepting this draft.",
            )
        };
        Ok(ProductDesignInspectSourcesResult {
            project_id: input.project_id.to_string(),
            card_id: input.card_id.clone(),
            sources,
            limitations: vec![limitation.to_owned()],
        })
    }

    pub fn get_design(
        &self,
        project: &ProjectId,
    ) -> Result<ProductDesignSnapshot, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        super::product::require_project(&conn, project)?;
        get_design(&conn, project.as_str()).map_err(super::product::map_error)
    }

    pub fn apply_design_command(
        &self,
        actor: &str,
        session: &str,
        input: &ProductDesignCommandInput,
    ) -> Result<ProductDesignSnapshot, ProductTargetRequestError> {
        let _guard = crate::workflow_board_locks::try_acquire_product_edit(&self.orchestrator, input.project_id.as_str())
            .map_err(|()| ProductTargetRequestError::new(Code::InvalidTransition, "An Execute dispatch is starting. Retry this design action after dispatch finishes."))?;
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        super::product::require_project(&conn, &input.project_id)?;
        let root = sources::workspace_root(&conn, &input.project_id)?;
        let snapshot = apply_design_command_with_source_validation(
            &conn,
            input,
            actor,
            session,
            &crate::outbox_state::utc_now_iso(),
            &mut |content| sources::verify(&root, content),
        )
        .map_err(super::product::map_error)?;
        drop(conn);
        self.notify_project(input.project_id.as_str());
        Ok(snapshot)
    }
}
