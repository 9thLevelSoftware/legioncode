//! Unary WS RPC handlers for `workflowBoard.{getCard,getArtifact,createCard,updateSpec,approveSpec,startStage}`.

use legion_contracts::workflow_board::design::{
    ProductDesignCommandInput, ProductDesignInspectSourcesInput,
};
use legion_contracts::workflow_board::release::{
    ProductReleaseCommandInput, WorkflowBoardGetRequirementTracePageInput,
};
use std::sync::Arc;

use legion_contracts::workflow_board::product::{
    ProductTargetCommandInput, ProductTargetErrorCode, ProductTargetRequestError,
};
use legion_contracts::workflow_board::{
    SelectAcceptanceMethodInput, WorkflowBoardApprovePlanInput, WorkflowBoardApproveSpecInput,
    WorkflowBoardChallengeStepInput, WorkflowBoardCreateCardInput, WorkflowBoardExploreStepInput,
    WorkflowBoardGetArtifactInput, WorkflowBoardGetCardInput, WorkflowBoardListDecisionsInput,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardReturnForRevisionInput,
    WorkflowBoardStartStageInput, WorkflowBoardSubscribeInput, WorkflowBoardUpdatePlanInput,
    WorkflowBoardUpdateSpecInput,
};
use legion_protocol::rpc_codec::RpcExit;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde::Serialize;
use serde_json::{Value, json};

use super::{AppState, parse_payload, rpc_fail, rpc_fail_obj};

pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    if tag == "workflowBoard.inspectDesignSources" {
        return handle_inspect_design_sources(state, payload);
    }
    if tag == "workflowBoard.getRequirementTracePage" {
        let request: WorkflowBoardGetRequirementTracePageInput = match parse_payload(payload) {
            Ok(input) => input,
            Err(exit) => return exit,
        };
        let Some(board) = &state.runtime_http.workflow_board else {
            return product_unavailable();
        };
        return product_result(board.get_requirement_trace_page(&request));
    }
    if matches!(
        tag,
        "workflowBoard.getProductTarget"
            | "workflowBoard.exportProductIntent"
            | "workflowBoard.getDesign"
            | "workflowBoard.getRelease"
            | "workflowBoard.getLocalDeliveryTarget"
            | "workflowBoard.getExecutionObjective"
    ) {
        return get_product_view(state, tag, payload);
    }
    let Some(ref board) = state.runtime_http.workflow_board else {
        return board_err(&WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            "Workflow board service is unavailable.",
        ));
    };
    match tag {
        "workflowBoard.getCard" => handle_get_card(board, payload),
        "workflowBoard.previewDecisionRevision" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_decision_revision(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.decisionRevisionHistory" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.decision_revision_history(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getDecisionInvestigationProbeState" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.get_decision_investigation_probe_state(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.assessIntakeSources" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.assess_intake_sources(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.previewIntegrationRef" => match parse_payload(payload) {
            Ok(input) => product_result(board.preview_integration_ref(&input).await),
            Err(exit) => exit,
        },
        "workflowBoard.integrationRefRecovery" => match parse_payload(payload) {
            Ok(input) => product_result(board.integration_ref_recovery(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.listDecisions" => handle_list_decisions(board, payload),
        "workflowBoard.getDecisionGraph" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.get_decision_graph(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.previewCliDecisionAdoption" => {
            super::workflow_board_cli_decisions::preview(board, payload)
        }
        "workflowBoard.previewCliComponentAssurance" => match parse_payload(payload) {
            Ok(input) => to_rpc_result(board.preview_cli_component_assurance(&input)),
            Err(exit) => exit,
        },
        "workflowBoard.getArtifact" => handle_get_artifact(board, payload),
        "workflowBoard.createCard" => handle_create_card(board, payload),
        "workflowBoard.updateSpec" => handle_update_spec(board, payload).await,
        method if requires_principal(method) => approval_principal_required(),
        "workflowBoard.startStage" => handle_start_stage(board, payload).await,
        "workflowBoard.exploreStep" => handle_explore_step(board, payload).await,
        "workflowBoard.challengeStep" => handle_challenge_step(board, payload).await,
        "workflowBoard.updatePlan" => handle_update_plan(board, payload).await,
        "workflowBoard.returnForRevision" => handle_return_for_revision(board, payload).await,
        "workflowBoard.pauseCard"
        | "workflowBoard.resumeCard"
        | "workflowBoard.retryStep"
        | "workflowBoard.proposeAmendment"
        | "workflowBoard.resolveFinding"
        | "workflowBoard.recordManualAcceptance"
        | "workflowBoard.approveDelivery"
        | "workflowBoard.getCardDiff" => {
            super::workflow_board_m3::dispatch(board, tag, payload).await
        }
        "workflowBoard.previewCliImport" | "workflowBoard.applyCliImport" => {
            super::workflow_board_m4::dispatch(board, tag, payload)
        }
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    }
}

fn get_product_view(state: &AppState, tag: &str, payload: Value) -> RpcExit {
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

fn handle_inspect_design_sources(state: &AppState, payload: Value) -> RpcExit {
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

pub(super) fn approval_principal_required() -> RpcExit {
    board_err(&WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "An authenticated human approval principal and session are required.",
    ))
}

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

fn product_unavailable() -> RpcExit {
    product_result::<()>(Err(ProductTargetRequestError::new(
        ProductTargetErrorCode::InternalError,
        "The product workflow service is unavailable.",
    )))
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

pub(super) fn product_result<T: Serialize>(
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

pub(super) fn board_err(err: &WorkflowBoardRequestError) -> RpcExit {
    rpc_fail_obj(serde_json::to_value(err).unwrap_or_else(|_| {
        json!({
            "_tag": "WorkflowBoardRequestError",
            "code": "internal_error",
            "message": err.message,
        })
    }))
}

pub(super) fn to_rpc_result<T: Serialize>(res: Result<T, WorkflowBoardRequestError>) -> RpcExit {
    match res {
        Ok(val) => match serde_json::to_value(val) {
            Ok(value) => RpcExit::Success { value },
            Err(err) => board_err(&WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InternalError,
                err.to_string(),
            )),
        },
        Err(err) => board_err(&err),
    }
}

fn handle_get_card(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardGetCardInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.get_card_detail(&req))
}

fn handle_list_decisions(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let input: WorkflowBoardListDecisionsInput = match parse_payload(payload) {
        Ok(input) => input,
        Err(error) => return error,
    };
    to_rpc_result(board.list_decisions(&input))
}

fn handle_get_artifact(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardGetArtifactInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.get_artifact(&req))
}

fn handle_create_card(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardCreateCardInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.create_card(&req))
}

async fn handle_update_spec(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardUpdateSpecInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.update_spec(&req).await)
}

async fn handle_start_stage(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardStartStageInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.start_stage(&req).await)
}

async fn handle_explore_step(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardExploreStepInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.explore_step(&req).await)
}

async fn handle_challenge_step(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardChallengeStepInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.challenge_step(&req).await)
}

async fn handle_update_plan(board: &ProjectWorkflowBoardService, payload: Value) -> RpcExit {
    let req: WorkflowBoardUpdatePlanInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.update_plan(&req).await)
}

async fn handle_return_for_revision(
    board: &ProjectWorkflowBoardService,
    payload: Value,
) -> RpcExit {
    let req: WorkflowBoardReturnForRevisionInput = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    to_rpc_result(board.return_for_revision(&req).await)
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

fn requires_principal(method: &str) -> bool {
    matches!(
        method,
        "workflowBoard.setDecisionGraph"
            | "workflowBoard.adoptAssessedCliDraft"
            | "workflowBoard.confirmCliSpecMapping"
            | "workflowBoard.confirmCliPlanMapping"
            | "workflowBoard.bindCliComponentAssurance"
            | "workflowBoard.runCliComponentAssurance"
            | "workflowBoard.runCliVerificationOutput"
            | "workflowBoard.runLocalDelivery"
            | "workflowBoard.reconcileLocalDelivery"
            | "workflowBoard.advanceIntegrationRef"
            | "workflowBoard.reconcileIntegrationRef"
            | "workflowBoard.qualifyReviewFinding"
            | "workflowBoard.getReviewRemediation"
            | "workflowBoard.authorizeStageDraft"
            | "workflowBoard.getStageDraftAuthorization"
            | "workflowBoard.revokeStageDraftAuthorization"
            | "workflowBoard.selectCliComparisonOption"
            | "workflowBoard.adoptCliDecisionGraph"
            | "workflowBoard.completeCliMethodCatalog"
            | "workflowBoard.approveSpec"
            | "workflowBoard.approvePlan"
            | "workflowBoard.selectAcceptanceMethod"
            | "workflowBoard.proposeDecisionRevision"
            | "workflowBoard.acceptDecisionRevision"
            | "workflowBoard.withdrawDecisionRevision"
    )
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

async fn dispatch_decision_revision(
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
