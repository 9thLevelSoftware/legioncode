use legion_contracts::permissions::EnvironmentScope;
use legion_contracts::workflow_board::{
    WorkflowBoardApproveDeliveryInput, WorkflowBoardApproveDeliveryResult,
    WorkflowBoardApprovePlanInput, WorkflowBoardApprovePlanResult, WorkflowBoardApproveSpecInput,
    WorkflowBoardApproveSpecResult, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
};

use crate::ProjectWorkflowBoardService;

pub(crate) fn require_approval_session(
    conn: &rusqlite::Connection,
    actor: &str,
    session: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(session) = session else {
        return Ok(());
    };
    if !matches!((actor, session), ("local", "local") | ("owner", "dev"))
        && !legion_persistence::auth_records::active_human_session_grants(
            conn,
            actor,
            session,
            EnvironmentScope::OrchestrationOperate,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "The approval session no longer grants orchestration:operate; reconnect before approving workflow state.",
        ));
    }
    Ok(())
}

pub(crate) fn record_approval_session(
    conn: &rusqlite::Connection,
    approval_id: &str,
    session: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(session) = session else {
        return Ok(());
    };
    let affected = conn.execute(
        "UPDATE workflow_board_approvals SET metadata_json=json_set(metadata_json,'$.approvedSession',?2) WHERE id=?1",
        rusqlite::params![approval_id, session],
    ).map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    if affected != 1 {
        return Err(crate::workflow_board_types::internal(
            "Approval receipt unavailable for session attribution",
        ));
    }
    Ok(())
}

impl ProjectWorkflowBoardService {
    pub async fn approve_spec_authenticated(
        &self,
        input: &WorkflowBoardApproveSpecInput,
        actor: &str,
        session: &str,
    ) -> Result<WorkflowBoardApproveSpecResult, WorkflowBoardRequestError> {
        crate::workflow_board_spec_approve::approve_spec_impl(
            self.orchestrator_ref(),
            input,
            actor,
            Some(session),
            self.component_asset_catalog_path(),
            |pid| self.notify_project_change(pid),
        )
        .await
    }
    pub async fn approve_plan_authenticated(
        &self,
        input: &WorkflowBoardApprovePlanInput,
        actor: &str,
        session: &str,
    ) -> Result<WorkflowBoardApprovePlanResult, WorkflowBoardRequestError> {
        crate::workflow_board_plan::approve_plan_impl(
            self.orchestrator_ref(),
            input,
            actor,
            Some(session),
            self.component_asset_catalog_path(),
            |pid| self.notify_project_change(pid),
        )
        .await
    }
    pub async fn approve_delivery_authenticated(
        &self,
        input: &WorkflowBoardApproveDeliveryInput,
        actor: &str,
        session: &str,
    ) -> Result<WorkflowBoardApproveDeliveryResult, WorkflowBoardRequestError> {
        crate::workflow_board_ship_ops::approve_delivery_impl(
            self.orchestrator_ref(),
            input,
            actor,
            Some(session),
            self.component_asset_catalog_path(),
            |pid| self.notify_project_change(pid),
        )
        .await
    }
}
