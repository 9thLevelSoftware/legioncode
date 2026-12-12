use super::{
    AppState, ProductDesignCommandInput, ProductDesignInspectSourcesInput,
    ProductReleaseCommandInput, ProductTargetCommandInput, ProductTargetErrorCode,
    ProductTargetRequestError, RpcExit, Serialize, Value, WorkflowBoardSubscribeInput, json,
    parse_payload, rpc_fail_obj,
};

pub(super) fn get_product_view(state: &AppState, tag: &str, payload: Value) -> RpcExit {
    let req: WorkflowBoardSubscribeInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    match tag {
        "workflowBoard.getExecutionObjective" => {
            product_result(board.get_project_execution_objective(&req.project_id))
        }
        "workflowBoard.getRelease" => product_result(board.get_release(&req.project_id)),
        "workflowBoard.getLocalDeliveryTarget" => {
            product_result(board.get_local_delivery_target(&req.project_id))
        }
        "workflowBoard.getDesign" => product_result(board.get_design(&req.project_id)),
        "workflowBoard.exportProductIntent" => {
            product_result(board.export_product_intent(&req.project_id))
        }
        _ => product_result(board.get_product_target(&req.project_id)),
    }
}

pub(in crate::serve) async fn dispatch_advance_integration_ref(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return product_unavailable();
    };
    match parse_payload(payload) {
        Ok(input) => product_result(board.advance_integration_ref(&input, actor, session).await),
        Err(exit) => exit,
    }
}

pub(in crate::serve) async fn dispatch_reconcile_integration_ref(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = state.runtime_http.workflow_board.as_ref() else {
        return product_unavailable();
    };
    match parse_payload(payload) {
        Ok(input) => product_result(
            board
                .reconcile_integration_ref(&input, actor, session)
                .await,
        ),
        Err(exit) => exit,
    }
}

pub(super) fn handle_inspect_design_sources(state: &AppState, payload: Value) -> RpcExit {
    let request: ProductDesignInspectSourcesInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(board.inspect_design_sources(&request))
}

pub(in crate::serve) fn dispatch_product_command(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: ProductTargetCommandInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(board.apply_product_target_command(actor_id, session_id, request))
}

pub(in crate::serve) fn dispatch_design_command(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: ProductDesignCommandInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(board.apply_design_command(actor_id, session_id, &request))
}

pub(in crate::serve) fn dispatch_release_command(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: ProductReleaseCommandInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(board.apply_release_command(actor_id, session_id, &request))
}

pub(in crate::serve) async fn dispatch_execution_objective_command(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::objective_rpc::ExecutionObjectiveCommandInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(
        board
            .apply_execution_objective_command(actor, session, &request)
            .await,
    )
}

pub(in crate::serve) async fn dispatch_release_native_check(
    state: &AppState,
    actor: &str,
    session: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::release::RunReleaseNativeCheckInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return product_unavailable();
    };
    product_result(
        board
            .run_release_native_check(actor, session, &request)
            .await,
    )
}

pub(in super::super) fn product_result<T: Serialize>(
    result: Result<T, ProductTargetRequestError>,
) -> RpcExit {
    match result {
        Ok(value) => match serde_json::to_value(value) {
            Ok(value) => RpcExit::Success { value },
            Err(_) => product_unavailable(),
        },
        Err(error) => rpc_fail_obj(json!(error)),
    }
}

pub(super) fn product_unavailable() -> RpcExit {
    product_result::<()>(Err(ProductTargetRequestError::new(
        ProductTargetErrorCode::InternalError,
        "The product workflow service is unavailable.",
    )))
}
