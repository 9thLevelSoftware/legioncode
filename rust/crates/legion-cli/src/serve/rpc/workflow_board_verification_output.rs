use super::{AppState, parse_payload, workflow_board::to_rpc_result};
use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

pub(in crate::serve) async fn dispatch_verification_output(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return to_rpc_result::<Value>(Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable",
        )));
    };
    match tag {
        "workflowBoard.previewCliVerificationOutput" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_verification_output(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getCliVerificationOutputHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.get_cli_verification_output_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.runCliVerificationOutput" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .run_cli_verification_output(
                        &input,
                        DecisionPrincipal {
                            subject: actor,
                            session,
                        },
                    )
                    .await,
            ),
            Err(exit) => exit,
        },
        _ => super::rpc_fail("UnsupportedRpcMethod", "Unknown verification output method"),
    }
}
