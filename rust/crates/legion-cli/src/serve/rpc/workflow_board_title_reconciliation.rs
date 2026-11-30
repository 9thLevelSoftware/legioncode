use legion_contracts::workflow_board::WorkflowBoardCliTitleTransitionPreflightInput;
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

use super::{AppState, parse_payload, rpc_fail, workflow_board::to_rpc_result};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProposeTitleSourceRevision {
    proposal_id: String,
    subject: WorkflowBoardCliTitleTransitionPreflightInput,
}

pub(in crate::serve) async fn dispatch_title_reconciliation(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return rpc_fail("InternalError", "Workflow board service is unavailable");
    };
    let principal = DecisionPrincipal {
        subject: actor,
        session,
    };
    match tag {
        "workflowBoard.previewCliTitleReconciliation" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_title_reconciliation(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getCliTitleReconciliationHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.cli_title_reconciliation_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.acceptCliTitleReconciliation" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .accept_cli_title_reconciliation(&input, principal)
                    .await,
            ),
            Err(exit) => exit,
        },
        "workflowBoard.getCliTitleSourceReviewHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.cli_title_source_review_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.previewCliSourceReturn" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_source_return(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getCliSourceReturnHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.cli_source_return_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.returnCliSourceForRevision" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .return_cli_source_for_revision(&input, principal)
                    .await,
            ),
            Err(exit) => exit,
        },
        "workflowBoard.previewCliOriginalSourceRestoration" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_original_source_restoration(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getCliOriginalSourceRestorationHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.cli_original_source_restoration_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.acceptCliOriginalSourceRestoration" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .accept_cli_original_source_restoration(&input, principal)
                    .await,
            ),
            Err(exit) => exit,
        },
        "workflowBoard.proposeCliTitleSourceRevision" => {
            match parse_payload::<ProposeTitleSourceRevision>(payload) {
                Ok(input) => to_rpc_result(board.propose_cli_title_source_revision(
                    &input.subject,
                    &input.proposal_id,
                    principal,
                )),
                Err(exit) => exit,
            }
        }
        "workflowBoard.reviewCliTitleSourceRevision" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(
                board
                    .review_cli_title_source_revision(&input, principal)
                    .await,
            ),
            Err(exit) => exit,
        },
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            "Unknown CLI title reconciliation method",
        ),
    }
}
