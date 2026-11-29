use super::{
    parse_payload,
    workflow_board::{approval_principal_required, to_rpc_result},
};
use crate::serve::AppState;
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

pub(in crate::serve) async fn dispatch_component_assurance(
    state: &AppState,
    actor: &str,
    session: &str,
    method: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    let principal = DecisionPrincipal {
        subject: actor,
        session,
    };
    match method {
        "workflowBoard.bindCliComponentAssurance" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.bind_cli_component_assurance(&input, principal).await),
            Err(exit) => exit,
        },
        "workflowBoard.runCliComponentAssurance" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.run_cli_component_assurance(&input, principal).await),
            Err(exit) => exit,
        },
        _ => approval_principal_required(),
    }
}

pub(in crate::serve) async fn dispatch_component_assurance_set(
    state: &AppState,
    actor: &str,
    session: &str,
    method: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    let principal = DecisionPrincipal {
        subject: actor,
        session,
    };
    match method {
        "workflowBoard.previewCliComponentAssuranceSet" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_component_assurance_set(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getCliComponentAssuranceSet" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.get_cli_component_assurance_set(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.bindCliComponentAssuranceSet" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .bind_cli_component_assurance_set(&input, principal)
                    .await,
            ),
            Err(exit) => exit,
        },
        _ => approval_principal_required(),
    }
}
