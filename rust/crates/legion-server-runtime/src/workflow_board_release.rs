//! Project release evidence owned by the native workflow authority.

#[path = "workflow_board_git_integration.rs"]
mod git_integration;
#[path = "workflow_board_integration_ref.rs"]
mod integration_ref;
#[path = "workflow_board_release_check.rs"]
mod native_check;
pub(crate) use git_integration::verify_accepted_commit_source;
pub(crate) use native_check::source_tree::require_exact_tree as require_exact_git_tree_bytes;

use legion_contracts::ids::ProjectId;
use legion_contracts::permissions::EnvironmentScope;
use legion_contracts::workflow_board::product::{
    ProductTargetErrorCode, ProductTargetRequestError,
};
use legion_contracts::workflow_board::release::{
    ProductReleaseCommandInput, ProductReleaseSnapshot, ProductRequirementTraceability,
    WorkflowBoardGetRequirementTracePageInput,
};
use legion_persistence::auth_records::active_human_session_grants;
use legion_persistence::product_release_repo::{
    get_release, get_requirement_trace_page, replay_release_command,
};

use super::ProjectWorkflowBoardService;

impl ProjectWorkflowBoardService {
    /// Loads release candidate facts and readiness for a project in this environment.
    pub fn get_release(
        &self,
        project_id: &ProjectId,
    ) -> Result<ProductReleaseSnapshot, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        super::product::require_project(&conn, project_id)?;
        get_release(&conn, project_id.as_str()).map_err(super::product::map_error)
    }

    /// Reads a bounded requirement trace page within the named accepted baseline.
    pub fn get_requirement_trace_page(
        &self,
        input: &WorkflowBoardGetRequirementTracePageInput,
    ) -> Result<ProductRequirementTraceability, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        super::product::require_project(&conn, &input.project_id)?;
        get_requirement_trace_page(&conn, input).map_err(super::product::map_error)
    }

    /// Applies an authenticated release command and publishes the new project state.
    pub fn apply_release_command(
        &self,
        actor: &str,
        session: &str,
        input: &ProductReleaseCommandInput,
    ) -> Result<ProductReleaseSnapshot, ProductTargetRequestError> {
        self.apply_release_command_guarded(actor, session, input, &|_| Ok(()))
    }
    pub(crate) fn apply_release_command_guarded(
        &self,
        actor: &str,
        session: &str,
        input: &ProductReleaseCommandInput,
        guard: &dyn Fn(
            &rusqlite::Connection,
        )
            -> Result<(), legion_persistence::product_target_repo::ProductTargetError>,
    ) -> Result<ProductReleaseSnapshot, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::product::internal_error())?;
        require_release_session(&conn, actor, session)?;
        super::product::require_project(&conn, &input.project_id)?;
        if let Some(replayed) = replay_release_command(&conn, input, actor, session)
            .map_err(super::product::map_error)?
        {
            return Ok(replayed);
        }
        let prepared =
            legion_persistence::product_release_repo::git_integration::prepare(&conn, input)
                .map_err(super::product::map_error)?;
        let snapshot = if let Some(prepared) = prepared {
            let root = release_project_root(&conn, &input.project_id)?;
            drop(conn);
            let collected = git_integration::collect(&root, prepared);
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| super::product::internal_error())?;
            require_release_session(&conn, actor, session)?;
            super::product::require_project(&conn, &input.project_id)?;
            if let Some(replayed) = replay_release_command(&conn, input, actor, session)
                .map_err(super::product::map_error)?
            {
                return Ok(replayed);
            }
            let collected = collected?;
            if release_project_root(&conn, &input.project_id)? != root {
                return Err(ProductTargetRequestError::new(
                    ProductTargetErrorCode::InvalidTransition,
                    "Project source root changed during Git integration collection",
                ));
            }
            legion_persistence::product_release_repo::apply_release_command_collected_guarded(
                &conn,
                input,
                actor,
                session,
                &crate::outbox_state::utc_now_iso(),
                Some(&collected),
                guard,
            )
            .map_err(super::product::map_error)?
        } else {
            let snapshot =
                legion_persistence::product_release_repo::apply_release_command_collected_guarded(
                    &conn,
                    input,
                    actor,
                    session,
                    &crate::outbox_state::utc_now_iso(),
                    None,
                    guard,
                )
                .map_err(super::product::map_error)?;
            drop(conn);
            snapshot
        };
        self.notify_project(input.project_id.as_str());
        Ok(snapshot)
    }
}

pub(super) fn release_project_root(
    conn: &rusqlite::Connection,
    project: &ProjectId,
) -> Result<std::path::PathBuf, ProductTargetRequestError> {
    conn.query_row(
        "SELECT workspace_root FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )
    .map(std::path::PathBuf::from)
    .map_err(|_| super::product::internal_error())
}
fn require_release_session(
    conn: &rusqlite::Connection,
    actor: &str,
    session: &str,
) -> Result<(), ProductTargetRequestError> {
    if !matches!((actor, session), ("local", "local") | ("owner", "dev"))
        && !active_human_session_grants(
            conn,
            actor,
            session,
            EnvironmentScope::OrchestrationOperate,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(|_| super::product::internal_error())?
    {
        return Err(ProductTargetRequestError::new(
            ProductTargetErrorCode::InvalidTransition,
            "The release session no longer grants orchestration:operate. Reconnect before changing delivery state.",
        ));
    }
    Ok(())
}
