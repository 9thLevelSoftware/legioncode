use std::sync::Arc;

use legion_protocol::rpc_codec::RpcExit;
use legion_server_runtime::architecture_service::{
    ArchitectureImpactInput, ArchitectureImportsInput, ArchitectureRequestError,
    ArchitectureService, ArchitectureSnapshotInput, ArchitectureSourceInput,
};
use serde::Serialize;
use serde_json::Value;

use super::{AppState, parse_payload, rpc_fail, rpc_fail_obj};

pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    let service = ArchitectureService::new(
        Arc::clone(state.orchestrator.sink().db()),
        state.paths.state_dir.join("architecture"),
    );
    match tag {
        "architecture.snapshot" | "architecture.refresh" => {
            let refresh = tag == "architecture.refresh";
            let input = match parse_payload::<ArchitectureSnapshotInput>(payload) {
                Ok(value) => value,
                Err(error) => return error,
            };
            blocking(move || {
                if refresh {
                    service.refresh(&input)
                } else {
                    service.snapshot(&input)
                }
            })
            .await
        }
        "architecture.impact" => {
            let input = match parse_payload::<ArchitectureImpactInput>(payload) {
                Ok(value) => value,
                Err(error) => return error,
            };
            blocking(move || service.impact(&input)).await
        }
        "architecture.imports" => {
            let input = match parse_payload::<ArchitectureImportsInput>(payload) {
                Ok(value) => value,
                Err(error) => return error,
            };
            blocking(move || service.imports(&input)).await
        }
        "architecture.source" => {
            let input = match parse_payload::<ArchitectureSourceInput>(payload) {
                Ok(value) => value,
                Err(error) => return error,
            };
            blocking(move || service.source(&input)).await
        }
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    }
}

async fn blocking<T, F>(operation: F) -> RpcExit
where
    T: Serialize + Send + 'static,
    F: FnOnce() -> Result<T, ArchitectureRequestError> + Send + 'static,
{
    match tokio::task::spawn_blocking(operation).await {
        Ok(Ok(value)) => match serde_json::to_value(value) {
            Ok(value) => RpcExit::Success { value },
            Err(error) => rpc_fail("ArchitectureRequestError", &error.to_string()),
        },
        Ok(Err(error)) => rpc_fail_obj(serde_json::to_value(error).unwrap_or(Value::Null)),
        Err(error) => rpc_fail_obj(serde_json::json!({
            "_tag": "ArchitectureRequestError", "code": "internal_error", "message": error.to_string(),
        })),
    }
}
