use super::{AppState, parse_payload, workflow_board::to_rpc_result};
use legion_contracts::workflow_board::{
    WorkflowBoardGetReviewRemediationInput, WorkflowBoardQualifyReviewFindingInput,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    WorkflowBoardReviewRemediationSnapshot, WorkflowBoardStageDraftAuthorization,
    WorkflowBoardStageDraftAuthorizationInput,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

pub(in crate::serve) async fn dispatch_review_remediation(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return to_rpc_result::<WorkflowBoardReviewRemediationSnapshot>(Err(
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InternalError,
                "Workflow board service is unavailable",
            ),
        ));
    };
    if tag == "workflowBoard.getReviewRemediation" {
        let input: WorkflowBoardGetReviewRemediationInput = match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
        return to_rpc_result(board.get_review_remediation(&input).await);
    }
    let input: WorkflowBoardQualifyReviewFindingInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    to_rpc_result(
        board
            .qualify_review_finding(
                &input,
                DecisionPrincipal {
                    subject: actor,
                    session,
                },
            )
            .await,
    )
}

pub(in crate::serve) async fn dispatch_stage_draft_authorization(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let input: WorkflowBoardStageDraftAuthorizationInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let (Some(board), Some(broker)) = (
        state.runtime_http.workflow_board.as_ref(),
        state.managed_spec_mcp.as_deref(),
    ) else {
        return to_rpc_result::<WorkflowBoardStageDraftAuthorization>(Err(
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                "Native Spec draft authorization is unavailable on this host",
            ),
        ));
    };
    let result = match tag {
        "workflowBoard.authorizeStageDraft" => {
            board
                .authorize_stage_draft(&input, actor, session, broker)
                .await
        }
        "workflowBoard.revokeStageDraftAuthorization" => {
            board
                .revoke_stage_draft_authorization(&input, actor, session, broker)
                .await
        }
        _ => {
            board
                .get_stage_draft_authorization(&input, actor, session, broker)
                .await
        }
    };
    to_rpc_result(result)
}
