//! Authenticated product commands within the native workflow service.

use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::product::{
    ProductTargetAction, ProductTargetCommandInput, ProductTargetErrorCode as Code,
    ProductTargetRequestError, ProductTargetSnapshot,
};
use legion_persistence::product_target_repo::{
    ProductIntentBundle, ProductTargetCommand, ProductTargetError, apply_product_command,
    export_product_intent, get_product,
};
use rusqlite::Connection;

use super::ProjectWorkflowBoardService;
use crate::outbox_state::utc_now_iso;

#[cfg(test)]
#[path = "workflow_board_product_tests.rs"]
mod tests;

impl ProjectWorkflowBoardService {
    /// Reads current and candidate intent for a project in this environment.
    pub fn get_product_target(
        &self,
        project_id: &ProjectId,
    ) -> Result<ProductTargetSnapshot, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| internal_error())?;
        require_project(&conn, project_id)?;
        get_product(&conn, project_id.as_str()).map_err(map_error)
    }

    /// Exports portable intent for an existing project in this environment.
    pub fn export_product_intent(
        &self,
        project_id: &ProjectId,
    ) -> Result<Option<ProductIntentBundle>, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| internal_error())?;
        require_project(&conn, project_id)?;
        export_product_intent(&conn, project_id.as_str()).map_err(map_error)
    }

    /// Applies a client command using identity supplied by the authenticated transport.
    pub fn apply_product_target_command(
        &self,
        actor_id: &str,
        session_id: &str,
        input: ProductTargetCommandInput,
    ) -> Result<ProductTargetSnapshot, ProductTargetRequestError> {
        let _product_guard = match &input.action {
            ProductTargetAction::AcceptBaseline { .. } | ProductTargetAction::LinkCard { .. } => {
                Some(crate::workflow_board_locks::try_acquire_product_edit(
                    &self.orchestrator, input.project_id.as_str(),
                ).map_err(|()| ProductTargetRequestError::new(
                    Code::InvalidTransition,
                    "An Execute dispatch is starting in this project. Retry this product change after dispatch finishes.",
                ))?)
            }
            _ => None,
        };
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| internal_error())?;
        require_project(&conn, &input.project_id)?;
        let command = ProductTargetCommand {
            project_id: input.project_id.as_str().to_owned(),
            command_id: input.command_id,
            actor_id: actor_id.to_owned(),
            session_id: session_id.to_owned(),
            expected_revision: input.expected_revision,
            expected_baseline_id: input.expected_baseline_id,
            action: input.action,
        };
        let result = apply_product_command(&conn, &command, &utc_now_iso()).map_err(map_error)?;
        drop(conn);
        self.notify_project(&command.project_id);
        Ok(result)
    }
}

pub(super) fn require_project(
    conn: &Connection,
    project_id: &ProjectId,
) -> Result<(), ProductTargetRequestError> {
    let exists = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM projection_projects WHERE project_id = ?1 AND deleted_at IS NULL)",
            [project_id.as_str()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|_| internal_error())?;
    if exists {
        Ok(())
    } else {
        Err(ProductTargetRequestError::new(
            Code::ProjectNotFound,
            "The project is unavailable in this environment.",
        ))
    }
}

pub(super) fn internal_error() -> ProductTargetRequestError {
    ProductTargetRequestError::new(Code::InternalError, "Couldn't access the product target.")
}

pub(super) fn map_error(error: ProductTargetError) -> ProductTargetRequestError {
    match error {
        ProductTargetError::RevisionConflict {
            actual_revision, ..
        } => {
            let mut response = ProductTargetRequestError::new(
                Code::RevisionConflict,
                "The product changed. Refresh before applying this action.",
            );
            response.current_revision = Some(actual_revision);
            response
        }
        ProductTargetError::BaselineConflict {
            actual_baseline_id, ..
        } => {
            let mut response = ProductTargetRequestError::new(
                Code::BaselineConflict,
                "Accepted intent changed. Review the current baseline before applying this action.",
            );
            response.current_baseline_id = actual_baseline_id;
            response
        }
        ProductTargetError::CommandConflict { .. } => ProductTargetRequestError::new(
            Code::CommandConflict,
            "This command ID was used for a different request.",
        ),
        ProductTargetError::InvalidInput(message) => {
            ProductTargetRequestError::new(Code::InvalidInput, message)
        }
        ProductTargetError::InvalidTransition(message) => {
            ProductTargetRequestError::new(Code::InvalidTransition, message)
        }
        ProductTargetError::CardNotFound { .. } => ProductTargetRequestError::new(
            Code::CardNotFound,
            "The workflow card is unavailable in this project.",
        ),
        _ => internal_error(),
    }
}
