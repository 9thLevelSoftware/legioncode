use super::{
    AppState, ProjectWorkflowBoardService, RpcExit, SelectAcceptanceMethodInput, Value,
    WorkflowBoardApprovePlanInput, WorkflowBoardApproveSpecInput, WorkflowBoardChallengeStepInput,
    WorkflowBoardCreateCardInput, WorkflowBoardExploreStepInput, WorkflowBoardGetArtifactInput,
    WorkflowBoardGetCardInput, WorkflowBoardListDecisionsInput, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowBoardReturnForRevisionInput,
    WorkflowBoardStartStageInput, WorkflowBoardUpdatePlanInput, WorkflowBoardUpdateSpecInput,
    approval_principal_required, board_err, parse_payload, to_rpc_result,
};

pub(in crate::serve) async fn dispatch_workflow_approval(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    match tag {
        "workflowBoard.approveSpec" => {
            match parse_payload::<WorkflowBoardApproveSpecInput>(payload) {
                Ok(request) => to_rpc_result(
                    board
                        .approve_spec_authenticated(&request, actor, session)
                        .await,
                ),
                Err(exit) => exit,
            }
        }
        "workflowBoard.approvePlan" => {
            match parse_payload::<WorkflowBoardApprovePlanInput>(payload) {
                Ok(request) => to_rpc_result(
                    board
                        .approve_plan_authenticated(&request, actor, session)
                        .await,
                ),
                Err(exit) => exit,
            }
        }
        "workflowBoard.selectAcceptanceMethod" => {
            match parse_payload::<SelectAcceptanceMethodInput>(payload) {
                Ok(request) => to_rpc_result(
                    board
                        .select_acceptance_method_authenticated(&request, actor, session)
                        .await,
                ),
                Err(exit) => exit,
            }
        }
        "workflowBoard.approveDelivery" => match parse_payload::<
            legion_contracts::workflow_board::WorkflowBoardApproveDeliveryInput,
        >(payload)
        {
            Ok(request) => to_rpc_result(
                board
                    .approve_delivery_authenticated(&request, actor, session)
                    .await,
            ),
            Err(exit) => exit,
        },
        _ => approval_principal_required(),
    }
}

pub(in crate::serve) async fn dispatch_manual_acceptance(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::WorkflowBoardRecordManualAcceptanceInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable.",
        ));
    };
    to_rpc_result(
        board
            .record_manual_acceptance_authenticated(&request, actor, session)
            .await,
    )
}

pub(in crate::serve) async fn dispatch_start_stage(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable.",
        ));
    };
    let Some(broker) = state.managed_spec_mcp.as_deref() else {
        return handle_start_stage(board, payload).await;
    };
    let request: WorkflowBoardStartStageInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    to_rpc_result(
        board
            .start_stage_authenticated(&request, actor, session, broker)
            .await,
    )
}

pub(in crate::serve) async fn dispatch_retry_step(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::WorkflowBoardRetryStepInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable.",
        ));
    };
    to_rpc_result(
        board
            .retry_step_authenticated(&request, actor, session)
            .await,
    )
}

pub(super) fn handle_get_card(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardGetCardInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.get_card_detail(&req))
}

pub(super) fn handle_list_decisions(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let input: WorkflowBoardListDecisionsInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(error) => return error,
    };
    to_rpc_result(board.list_decisions(&input))
}

pub(super) fn handle_get_artifact(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardGetArtifactInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.get_artifact(&req))
}

pub(super) fn handle_create_card(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardCreateCardInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.create_card(&req))
}

pub(super) async fn handle_update_spec(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardUpdateSpecInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.update_spec(&req).await)
}

pub(super) async fn handle_start_stage(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardStartStageInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.start_stage(&req).await)
}

pub(super) async fn handle_explore_step(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardExploreStepInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.explore_step(&req).await)
}

pub(super) async fn handle_challenge_step(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardChallengeStepInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.challenge_step(&req).await)
}

pub(super) async fn handle_update_plan(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardUpdatePlanInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.update_plan(&req).await)
}

pub(super) async fn handle_return_for_revision(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardReturnForRevisionInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.return_for_revision(&req).await)
}

pub(super) async fn handle_unlink_chat(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: legion_contracts::workflow_board::WorkflowBoardUnlinkChatInput =
        match parse_payload(payload) {
            Ok(p) => p,
            Err(e) => return e,
        };
    to_rpc_result(board.unlink_chat(&req).await)
}
