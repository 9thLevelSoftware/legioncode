//! Unary WebSocket RPC handlers for all 12 `workbench.*` methods (`@legioncode/contracts`).

use std::sync::Arc;

use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::{
    HermesYamlImportInput, WorkbenchArchiveRunInput, WorkbenchGetContextPackInput,
    WorkbenchGetHarnessHealthInput, WorkbenchListArchivesInput, WorkbenchListLessonsInput,
    WorkbenchProposeLessonInput, WorkbenchQualifyRuntimeInput, WorkbenchRefreshContextPackInput,
    WorkbenchRequestError, WorkbenchRequestErrorCode, WorkbenchResolveLessonInput,
    WorkbenchSetAutonomyModeInput, WorkbenchUpdateHarnessPolicyInput,
};
use legion_protocol::rpc_codec::RpcExit;
use legion_server_runtime::WorkbenchService;
use legion_workflows::feedback_types::FeedbackMode;
use serde::Serialize;
use serde_json::{Value, json};

use super::workflows_feedback::read_feedback_mode;
use super::{AppState, parse_payload, rpc_fail, rpc_fail_obj};

/// Dispatches all 12 `workbench.*` unary RPC calls with explicit [`RpcCallerKind`] enforcement.
pub(crate) async fn dispatch(
    state: &Arc<AppState>,
    caller_kind: RpcCallerKind,
    tag: &str,
    payload: Value,
) -> RpcExit {
    let svc = WorkbenchService::new(
        Arc::clone(state.orchestrator.sink().db()),
        state.runtime_http.workflow_manager.clone(),
    );
    let fb_on = read_feedback_mode(state) != FeedbackMode::Off;

    match tag {
        "workbench.getContextPack" => {
            match parse_payload::<WorkbenchGetContextPackInput>(payload) {
                Ok(req) => to_wb_exit(svc.get_context_pack(&req, fb_on)),
                Err(e) => e,
            }
        }
        "workbench.refreshContextPack" => {
            match parse_payload::<WorkbenchRefreshContextPackInput>(payload) {
                Ok(req) => to_wb_exit(svc.refresh_context_pack(&req, fb_on)),
                Err(e) => e,
            }
        }
        "workbench.getHarnessHealth" => {
            match parse_payload::<WorkbenchGetHarnessHealthInput>(payload) {
                Ok(req) => to_wb_exit(svc.get_harness_health(&req).await),
                Err(e) => e,
            }
        }
        "workbench.setAutonomyMode" => {
            match parse_payload::<WorkbenchSetAutonomyModeInput>(payload) {
                Ok(req) => to_wb_exit(svc.set_autonomy_mode(caller_kind, &req)),
                Err(e) => e,
            }
        }
        "workbench.updateHarnessPolicy" => {
            match parse_payload::<WorkbenchUpdateHarnessPolicyInput>(payload) {
                Ok(req) => to_wb_exit(svc.update_harness_policy(caller_kind, &req)),
                Err(e) => e,
            }
        }
        "workbench.qualifyRuntime" => {
            match parse_payload::<WorkbenchQualifyRuntimeInput>(payload) {
                Ok(req) => to_wb_exit(svc.qualify_runtime(&req).await),
                Err(e) => e,
            }
        }
        "workbench.listLessons" => match parse_payload::<WorkbenchListLessonsInput>(payload) {
            Ok(req) => to_wb_exit(svc.list_lessons(&req)),
            Err(e) => e,
        },
        "workbench.proposeLesson" => match parse_payload::<WorkbenchProposeLessonInput>(payload) {
            Ok(req) => to_wb_exit(svc.propose_lesson(&req)),
            Err(e) => e,
        },
        "workbench.resolveLesson" => match parse_payload::<WorkbenchResolveLessonInput>(payload) {
            Ok(req) => to_wb_exit(svc.resolve_lesson(caller_kind, "client", &req)),
            Err(e) => e,
        },
        "workbench.listArchives" => match parse_payload::<WorkbenchListArchivesInput>(payload) {
            Ok(req) => to_wb_exit(svc.list_archives(&req)),
            Err(e) => e,
        },
        "workbench.archiveRun" => match parse_payload::<WorkbenchArchiveRunInput>(payload) {
            Ok(req) => to_wb_exit(svc.archive_run(&req, fb_on)),
            Err(e) => e,
        },
        "workbench.importHermesYaml" => match parse_payload::<HermesYamlImportInput>(payload) {
            Ok(req) => to_wb_exit(svc.import_hermes_yaml(&req)),
            Err(e) => e,
        },
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    }
}

fn to_wb_exit<T: Serialize>(res: Result<T, WorkbenchRequestError>) -> RpcExit {
    match res {
        Ok(val) => match serde_json::to_value(val) {
            Ok(value) => RpcExit::Success { value },
            Err(err) => wb_err(&WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::InternalError,
                err.to_string(),
            )),
        },
        Err(err) => wb_err(&err),
    }
}

fn wb_err(err: &WorkbenchRequestError) -> RpcExit {
    rpc_fail_obj(serde_json::to_value(err).unwrap_or_else(|_| {
        json!({
            "_tag": "WorkbenchRequestError",
            "code": "internal_error",
            "message": err.message,
        })
    }))
}
