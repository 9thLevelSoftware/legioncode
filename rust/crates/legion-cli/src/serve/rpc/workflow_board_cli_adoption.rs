use super::{
    parse_payload,
    workflow_board::{approval_principal_required, to_rpc_result},
};
use crate::serve::AppState;
use legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

pub(in crate::serve) fn dispatch_assessed_cli_adoption(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let request: WorkflowBoardAdoptAssessedCliDraftInput = match parse_payload(payload) {
        Ok(value) => value,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    to_rpc_result(board.adopt_assessed_cli_draft_authenticated(&request, actor, session))
}
