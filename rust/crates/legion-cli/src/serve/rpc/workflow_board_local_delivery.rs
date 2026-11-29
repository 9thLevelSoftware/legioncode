use super::{AppState, parse_payload, workflow_board::product_result};
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;
pub(in crate::serve) fn dispatch_local_delivery(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return super::rpc_fail("InternalError", "Workflow board unavailable");
    };
    let input = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    match tag {
        "workflowBoard.runLocalDelivery" => {
            product_result(board.run_configured_local_delivery(actor, session, &input))
        }
        "workflowBoard.reconcileLocalDelivery" => {
            product_result(board.reconcile_configured_local_delivery(actor, session, &input))
        }
        _ => super::rpc_fail("UnsupportedRpcMethod", "Unknown local delivery method"),
    }
}
