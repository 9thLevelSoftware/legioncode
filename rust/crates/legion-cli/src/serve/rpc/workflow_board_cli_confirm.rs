use super::{
    parse_payload,
    workflow_board::{approval_principal_required, to_rpc_result},
};
use crate::serve::AppState;
use legion_contracts::{
    ids::{ProjectId, WorkflowCardId},
    workflow_board::{
        WorkflowBoardCliMappingConfirmationResult as Output, WorkflowBoardCliMappingPhase as Phase,
        WorkflowBoardConfirmCliPlanMappingInput as PlanInput,
        WorkflowBoardConfirmCliSpecMappingInput as SpecInput, WorkflowBoardRequestError as Error,
        WorkflowBoardRequestErrorCode as Code,
    },
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping::ConfirmPlanMappingInput,
    cli_adoption_receipts::{Phase as StoredPhase, Receipt},
    cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    decision_delegation::DecisionPrincipal,
};
use legion_protocol::rpc_codec::RpcExit;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::Value;

pub(in crate::serve) async fn dispatch_cli_mapping_confirmation(
    state: &AppState,
    actor: &str,
    session: &str,
    method: &str,
    payload: Value,
) -> RpcExit {
    let Some(board) = &state.runtime_http.workflow_board else {
        return approval_principal_required();
    };
    let actor = DecisionPrincipal {
        subject: actor,
        session,
    };
    match method {
        "workflowBoard.confirmCliSpecMapping" => match parse_payload::<SpecInput>(payload) {
            Ok(input) => to_rpc_result(confirm_spec(board, &input, actor).await),
            Err(exit) => exit,
        },
        "workflowBoard.confirmCliPlanMapping" => match parse_payload::<PlanInput>(payload) {
            Ok(input) => to_rpc_result(confirm_plan(board, &input, actor).await),
            Err(exit) => exit,
        },
        _ => approval_principal_required(),
    }
}

async fn confirm_spec(
    board: &ProjectWorkflowBoardService,
    request: &SpecInput,
    actor: DecisionPrincipal<'_>,
) -> Result<Output, Error> {
    let input = ConfirmSpecMappingInput {
        receipt_id: request.receipt_id.clone(),
        card_id: request.card_id.to_string(),
        expected_revision: revision(request.expected_revision)?,
        expected_spec_digest: request.expected_spec_digest.clone(),
        expected_manifest_digest: request.expected_manifest_digest.clone(),
        predecessor_receipt_id: request.predecessor_receipt_id.clone(),
    };
    let receipt = board
        .confirm_cli_spec_mapping_for_project(&input, actor, &request.project_id)
        .await?;
    project_result(&request.project_id, receipt)
}

async fn confirm_plan(
    board: &ProjectWorkflowBoardService,
    request: &PlanInput,
    actor: DecisionPrincipal<'_>,
) -> Result<Output, Error> {
    let input = ConfirmPlanMappingInput {
        receipt_id: request.receipt_id.clone(),
        card_id: request.card_id.to_string(),
        expected_revision: revision(request.expected_revision)?,
        expected_plan_digest: request.expected_plan_digest.clone(),
        expected_manifest_digest: request.expected_manifest_digest.clone(),
        predecessor_receipt_id: request.predecessor_receipt_id.clone(),
        spec_receipt_id: request.spec_receipt_id.clone(),
    };
    let receipt = board
        .confirm_cli_plan_mapping_for_project(&input, actor, &request.project_id)
        .await?;
    project_result(&request.project_id, receipt)
}

fn revision(value: u64) -> Result<i64, Error> {
    i64::try_from(value).ok().filter(|v| *v > 0).ok_or_else(|| {
        Error::new(
            Code::InvalidInput,
            "Mapping revision must be a positive native revision",
        )
    })
}

fn project_result(project: &ProjectId, receipt: Receipt) -> Result<Output, Error> {
    let manifest = receipt.input.mapping_evidence["manifestDigest"]
        .as_str()
        .ok_or_else(|| {
            Error::new(
                Code::InternalError,
                "Confirmed mapping manifest is unavailable",
            )
        })?
        .to_owned();
    Ok(Output {
        receipt_id: receipt.input.receipt_id,
        receipt_digest: receipt.digest,
        project_id: project.clone(),
        card_id: WorkflowCardId::new(&receipt.input.card_id)
            .map_err(|e| Error::new(Code::InternalError, e.to_string()))?,
        phase: match receipt.input.phase {
            StoredPhase::Spec => Phase::Spec,
            StoredPhase::Plan => Phase::Plan,
        },
        card_revision: u64::try_from(receipt.input.expected_revision)
            .map_err(|e| Error::new(Code::InternalError, e.to_string()))?,
        subject_digest: receipt.input.subject_digest,
        manifest_digest: manifest,
        predecessor_receipt_id: receipt.input.predecessor_receipt_id,
        spec_receipt_id: receipt.input.spec_receipt_id,
        spec_receipt_digest: receipt.spec_receipt_digest,
        recorded_by: receipt.recorded_by,
        recorded_at: receipt.recorded_at,
    })
}
