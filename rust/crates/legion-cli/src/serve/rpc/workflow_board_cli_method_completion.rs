use super::{
    parse_payload,
    workflow_board::{approval_principal_required, to_rpc_result},
};
use crate::serve::AppState;
use legion_contracts::workflow_board::{
    WorkflowBoardCompleteCliMethodCatalogInput as Input, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_method_completion::CompleteMethodsInput, decision_delegation::DecisionPrincipal,
};
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;
pub(in crate::serve) async fn dispatch_cli_method_completion(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    let input: Input = match parse_payload(payload) {
        Ok(v) => v,
        Err(exit) => return exit,
    };
    let Some(revision) = i64::try_from(input.expected_revision)
        .ok()
        .filter(|r| *r > 0)
    else {
        return to_rpc_result::<()>(Err(Error::new(
            Code::InvalidInput,
            "Method completion requires a positive native revision",
        )));
    };
    let request = CompleteMethodsInput {
        receipt_id: input.receipt_id,
        card_id: input.card_id.to_string(),
        expected_revision: revision,
        expected_plan_digest: input.expected_plan_digest,
        expected_manifest_digest: input.expected_manifest_digest,
        expected_catalog_digest: input.expected_catalog_digest,
        expected_historical_digest: input.expected_historical_digest,
        predecessor_receipt_id: input.predecessor_receipt_id,
        local_methods: input.local_methods,
    };
    to_rpc_result(
        board
            .complete_cli_method_catalog_for_project(
                &request,
                DecisionPrincipal {
                    subject: actor,
                    session,
                },
                &input.project_id,
            )
            .await,
    )
}
