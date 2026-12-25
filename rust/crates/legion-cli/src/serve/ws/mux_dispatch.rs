//! Authenticated socket RPC routing shared by multiplexed requests.

use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

use super::super::stream_ctx::StreamContext;
use super::super::{dispatch_stream_rpc, is_streaming_rpc};
use crate::serve::rpc;
use crate::serve::ws_mcp::dispatch_unary_ws_rpc;

#[expect(
    clippy::too_many_lines,
    reason = "One flat table of authenticated socket methods"
)]
pub(super) async fn dispatch_socket_request(
    ctx: StreamContext,
    tag: &str,
    payload: Value,
) -> RpcExit {
    if is_streaming_rpc(tag) {
        return dispatch_stream_rpc(ctx, tag, payload).await;
    }
    let state = &ctx.state;
    let actor = &ctx.principal.subject;
    let session = &ctx.principal.session_id;
    match tag {
        "orchestration.dispatchCommand"
        | "orchestration.v2.dispatchCommand"
        | "orchestration.launchThread"
        | "orchestration.v2.launchThread" => {
            let kind = ctx.principal.caller_kind;
            rpc::with_chat_sender(state, actor, session, tag, payload, |payload| {
                dispatch_unary_ws_rpc(state, kind, tag, payload)
            })
            .await
        }
        "workflowBoard.approveSpec"
        | "workflowBoard.approvePlan"
        | "workflowBoard.selectAcceptanceMethod"
        | "workflowBoard.approveDelivery" => {
            rpc::dispatch_workflow_approval(state, actor, session, tag, payload).await
        }
        "workflowBoard.recordManualAcceptance" => {
            rpc::dispatch_manual_acceptance(state, actor, session, payload).await
        }
        "workflowBoard.startStage" => {
            rpc::dispatch_start_stage(state, actor, session, payload).await
        }
        "workflowBoard.retryStep" => rpc::dispatch_retry_step(state, actor, session, payload).await,
        "workflowBoard.applyExecutionObjectiveCommand" => {
            rpc::dispatch_execution_objective_command(state, actor, session, payload).await
        }
        "workflowBoard.runReleaseNativeCheck" => {
            rpc::dispatch_release_native_check(state, actor, session, payload).await
        }
        "workflowBoard.advanceIntegrationRef" => {
            rpc::dispatch_advance_integration_ref(state, actor, session, payload).await
        }
        "workflowBoard.reconcileIntegrationRef" => {
            rpc::dispatch_reconcile_integration_ref(state, actor, session, payload).await
        }
        "workflowBoard.authorizeStageDraft"
        | "workflowBoard.getStageDraftAuthorization"
        | "workflowBoard.revokeStageDraftAuthorization" => {
            rpc::dispatch_stage_draft_authorization(state, actor, session, tag, payload).await
        }
        "workflowBoard.getReviewRemediation" | "workflowBoard.qualifyReviewFinding" => {
            rpc::dispatch_review_remediation(state, actor, session, tag, payload).await
        }
        "workflowBoard.applyDesignCommand"
        | "workflowBoard.applyProductCommand"
        | "workflowBoard.runDecisionInvestigationProbe"
        | "workflowBoard.proposeDecisionRevision"
        | "workflowBoard.acceptDecisionRevision"
        | "workflowBoard.withdrawDecisionRevision"
        | "workflowBoard.recordDecisionFollowup"
        | "workflowBoard.setDecisionGraph"
        | "workflowBoard.manageDecisionDelegation"
        | "workflowBoard.getDecisionDelegations" => {
            rpc::dispatch_authenticated_board_action(state, actor, session, tag, payload).await
        }
        "workflowBoard.applyReleaseCommand" => {
            rpc::dispatch_release_command(state, actor, session, payload)
        }
        "workflowBoard.adoptAssessedCliDraft" => {
            rpc::dispatch_assessed_cli_adoption(state, actor, session, payload)
        }
        "workflowBoard.selectCliComparisonOption" => {
            rpc::dispatch_cli_comparison_selection(state, actor, session, payload).await
        }
        "workflowBoard.adoptCliDecisionGraph" => {
            rpc::dispatch_cli_decision_adoption(state, actor, session, payload).await
        }
        "workflowBoard.completeCliMethodCatalog" => {
            rpc::dispatch_cli_method_completion(state, actor, session, payload).await
        }
        "workflowBoard.confirmCliSpecMapping" | "workflowBoard.confirmCliPlanMapping" => {
            rpc::dispatch_cli_mapping_confirmation(state, actor, session, tag, payload).await
        }
        "workflowBoard.bindCliComponentAssurance" | "workflowBoard.runCliComponentAssurance" => {
            rpc::dispatch_component_assurance(state, actor, session, tag, payload).await
        }
        "workflowBoard.previewCliComponentAssuranceSet"
        | "workflowBoard.getCliComponentAssuranceSet"
        | "workflowBoard.bindCliComponentAssuranceSet" => {
            rpc::dispatch_component_assurance_set(state, actor, session, tag, payload).await
        }
        "workflowBoard.previewCliVerificationOutput"
        | "workflowBoard.getCliVerificationOutputHistory"
        | "workflowBoard.runCliVerificationOutput" => {
            rpc::dispatch_verification_output(state, actor, session, tag, payload).await
        }
        "workflowBoard.previewCliTitleReconciliation"
        | "workflowBoard.getCliTitleReconciliationHistory"
        | "workflowBoard.acceptCliTitleReconciliation"
        | "workflowBoard.getCliTitleSourceReviewHistory"
        | "workflowBoard.proposeCliTitleSourceRevision"
        | "workflowBoard.reviewCliTitleSourceRevision"
        | "workflowBoard.previewCliSourceReturn"
        | "workflowBoard.getCliSourceReturnHistory"
        | "workflowBoard.returnCliSourceForRevision"
        | "workflowBoard.previewCliOriginalSourceRestoration"
        | "workflowBoard.getCliOriginalSourceRestorationHistory"
        | "workflowBoard.acceptCliOriginalSourceRestoration" => {
            rpc::dispatch_title_reconciliation(state, actor, session, tag, payload).await
        }
        "workflowBoard.runLocalDelivery" | "workflowBoard.reconcileLocalDelivery" => {
            rpc::dispatch_local_delivery(state, actor, session, tag, payload)
        }
        _ => dispatch_unary_ws_rpc(state, ctx.principal.caller_kind, tag, payload).await,
    }
}
