use super::{
    parse_payload,
    workflow_board::{approval_principal_required, to_rpc_result},
};
use crate::serve::AppState;
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDecisionGraphInput, WorkflowBoardPreviewCliDecisionAdoptionInput,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_protocol::rpc_codec::RpcExit;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::Value;

pub(super) fn preview(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    match parse_payload::<WorkflowBoardPreviewCliDecisionAdoptionInput>(payload) {
        Ok(input) => to_rpc_result(board.preview_cli_decision_adoption(&input)),
        Err(exit) => exit,
    }
}

pub(in crate::serve) async fn dispatch_cli_decision_adoption(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let input: WorkflowBoardAdoptCliDecisionGraphInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    to_rpc_result(
        board
            .adopt_cli_decision_graph(
                &input,
                DecisionPrincipal {
                    subject: actor,
                    session,
                },
            )
            .await,
    )
}

pub(in crate::serve) async fn dispatch_cli_comparison_selection(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let input: legion_contracts::workflow_board::WorkflowBoardSelectCliComparisonOptionInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    to_rpc_result(
        board
            .select_cli_comparison_option(
                &input,
                DecisionPrincipal {
                    subject: actor,
                    session,
                },
            )
            .await,
    )
}
