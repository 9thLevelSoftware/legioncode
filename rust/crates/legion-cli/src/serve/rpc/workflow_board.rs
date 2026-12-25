//! Unary WS RPC handlers for `workflowBoard.{getCard,getArtifact,createCard,updateSpec,approveSpec,startStage}`.

#[path = "workflow_board_product.rs"]
mod product;
pub(super) use product::product_result;
pub(in crate::serve) use product::{
    dispatch_advance_integration_ref, dispatch_design_command,
    dispatch_execution_objective_command, dispatch_product_command,
    dispatch_reconcile_integration_ref, dispatch_release_command, dispatch_release_native_check,
};
use product::{get_product_view, handle_inspect_design_sources, product_unavailable};
#[path = "workflow_board_decisions.rs"]
mod decisions;
pub(in crate::serve) use decisions::dispatch_authenticated_board_action;
#[path = "workflow_board_authoring.rs"]
mod authoring;
pub(in crate::serve) use authoring::{
    dispatch_manual_acceptance, dispatch_retry_step, dispatch_start_stage,
    dispatch_workflow_approval,
};
use authoring::{
    handle_challenge_step, handle_create_card, handle_explore_step, handle_get_artifact,
    handle_get_card, handle_list_decisions, handle_return_for_revision, handle_start_stage,
    handle_unlink_chat, handle_update_plan, handle_update_spec,
};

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
        "workflowBoard.unlinkChat" => handle_unlink_chat(board, payload).await,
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

pub(super) fn approval_principal_required() -> RpcExit {
    board_err(&WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "An authenticated human approval principal and session are required.",
    ))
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
