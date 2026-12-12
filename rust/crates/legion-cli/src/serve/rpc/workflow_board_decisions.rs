use super::{
    AppState, RpcExit, Value, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    approval_principal_required, board_err, dispatch_design_command, dispatch_product_command,
    parse_payload, to_rpc_result,
};

pub(in crate::serve) async fn dispatch_decision_followup(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::WorkflowBoardRecordDecisionFollowupInput =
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
            .record_decision_followup(
                &request,
                legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
                    subject: actor_id,
                    session: session_id,
                },
            )
            .await,
    )
}

pub(in crate::serve) async fn dispatch_decision_graph(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    to_rpc_result(
        board
            .set_decision_graph(
                &request,
                legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
                    subject: actor_id,
                    session: session_id,
                },
            )
            .await,
    )
}

pub(in crate::serve) fn dispatch_decision_delegation(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;

    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable.",
        ));
    };
    let actor = DecisionPrincipal {
        subject: actor_id,
        session: session_id,
    };
    if tag == "workflowBoard.getDecisionDelegations" {
        return match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.get_decision_delegations(&input, actor)),
            Err(exit) => exit,
        };
    }
    match parse_payload(payload) {
        Ok(input) => to_rpc_result(board.manage_decision_delegation(&input, actor)),
        Err(exit) => exit,
    }
}

pub(in crate::serve) async fn dispatch_decision_investigation_probe(
    state: &AppState,
    actor_id: &str,
    session_id: &str,
    payload: Value,
) -> RpcExit {
    let request: legion_contracts::workflow_board::WorkflowBoardRunDecisionInvestigationProbeInput =
        match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable",
        ));
    };
    to_rpc_result(
        board
            .run_decision_investigation_probe(
                &request,
                legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
                    subject: actor_id,
                    session: session_id,
                },
            )
            .await,
    )
}

pub(in crate::serve) async fn dispatch_authenticated_board_action(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    match tag {
        "workflowBoard.applyDesignCommand" => {
            dispatch_design_command(state, actor, session, payload)
        }
        "workflowBoard.applyProductCommand" => {
            dispatch_product_command(state, actor, session, payload)
        }
        "workflowBoard.runDecisionInvestigationProbe" => {
            dispatch_decision_investigation_probe(state, actor, session, payload).await
        }
        "workflowBoard.proposeDecisionRevision"
        | "workflowBoard.acceptDecisionRevision"
        | "workflowBoard.withdrawDecisionRevision" => {
            dispatch_decision_revision(state, actor, session, tag, payload).await
        }
        "workflowBoard.recordDecisionFollowup" => {
            dispatch_decision_followup(state, actor, session, payload).await
        }
        "workflowBoard.setDecisionGraph" => {
            dispatch_decision_graph(state, actor, session, payload).await
        }
        "workflowBoard.manageDecisionDelegation" | "workflowBoard.getDecisionDelegations" => {
            dispatch_decision_delegation(state, actor, session, tag, payload)
        }
        _ => board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "Unknown authenticated board action",
        )),
    }
}

pub(super) async fn dispatch_decision_revision(
    state: &AppState,
    actor: &str,
    session: &str,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable",
        ));
    };
    let principal =
        legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
            subject: actor,
            session,
        };
    if tag == "workflowBoard.proposeDecisionRevision" {
        return match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.propose_decision_revision(&input, principal)),
            Err(exit) => exit,
        };
    }
    let input = match parse_payload(payload) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    if tag == "workflowBoard.acceptDecisionRevision" {
        to_rpc_result(Box::pin(board.accept_decision_revision(&input, principal)).await)
    } else {
        to_rpc_result(board.withdraw_decision_revision(&input, principal))
    }
}
