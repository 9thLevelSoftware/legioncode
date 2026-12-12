use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use legion_protocol::rpc_codec::RpcExit;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{AppState, parse_payload, rpc_fail_obj};

type RequestKey = (String, String);
type RequestEntry = (Uuid, oneshot::Sender<()>);

#[derive(Default)]
pub(crate) struct TileRequests(Mutex<HashMap<RequestKey, RequestEntry>>);

struct ActiveRequest {
    state: Arc<AppState>,
    key: RequestKey,
    token: Uuid,
}

impl Drop for ActiveRequest {
    fn drop(&mut self) {
        if let Ok(mut requests) = self.state.tile_assistant_requests.0.lock()
            && requests
                .get(&self.key)
                .is_some_and(|entry| entry.0 == self.token)
        {
            requests.remove(&self.key);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestIdentity {
    project_id: String,
    request_id: String,
}

pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    let identity = match parse_payload::<RequestIdentity>(payload.clone()) {
        Ok(value) => value,
        Err(error) => return error,
    };
    if identity.project_id.trim().is_empty()
        || identity.request_id.trim().is_empty()
        || identity.project_id.len() > 16_384
        || identity.request_id.len() > 128
    {
        return failure(
            "invalid_input",
            "A project and a valid request identifier are required.",
        );
    }
    let key = (identity.project_id, identity.request_id);
    if tag == "workflowBoard.tileCancel" {
        let entry = match state.tile_assistant_requests.0.lock() {
            Ok(mut requests) => requests.remove(&key),
            Err(_) => return failure("internal_error", "Tile assistant requests are unavailable."),
        };
        let cancelled = entry.is_some_and(|(_, sender)| sender.send(()).is_ok());
        return RpcExit::Success {
            value: json!({ "cancelled": cancelled }),
        };
    }

    let token = Uuid::new_v4();
    let (sender, cancelled) = oneshot::channel();
    {
        let Ok(mut requests) = state.tile_assistant_requests.0.lock() else {
            return failure("internal_error", "Tile assistant requests are unavailable.");
        };
        if requests.contains_key(&key) {
            return failure(
                "invalid_input",
                "This tile assistant request is already running.",
            );
        }
        if requests.len() >= 32 {
            return failure(
                "invalid_input",
                "Too many tile assistant requests are running.",
            );
        }
        requests.insert(key.clone(), (token, sender));
    }
    let _active = ActiveRequest {
        state: Arc::clone(state),
        key,
        token,
    };
    let operation = legion_server_runtime::tile_assistant::run(
        Arc::clone(state.orchestrator.sink().db()),
        state.paths.state_dir.join("architecture"),
        state.paths.settings_path.clone(),
        tag == "workflowBoard.tileValidate",
        payload,
        state.runtime_http.managed_policy.clone(),
    );
    tokio::select! {
        result = operation => match result {
            Ok(value) => RpcExit::Success { value },
            Err(error) => {
                for code in ["stale_context", "provider_failed", "internal_error"] {
                    if let Some(message) = error.strip_prefix(&format!("{code}: ")) {
                        return failure(code, message);
                    }
                }
                failure("invalid_input", &error)
            }
        },
        _ = cancelled => failure("cancelled", "Tile assistant request cancelled."),
    }
}

fn failure(code: &str, message: &str) -> RpcExit {
    rpc_fail_obj(json!({ "_tag": "TileAssistantError", "code": code, "message": message }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serve::rpc::tests_core::{assert_ok, build_test_state};

    #[tokio::test]
    async fn tile_round_trip_resolves_source_and_rejects_changed_checkout() {
        use crate::serve::rpc::{dispatch as route, tests_core::assert_err_tag};
        use axum::{Json, Router, routing::post};
        use legion_persistence::project_store::{CreateProjectInput, create_project};
        let (temporary, state) = build_test_state();
        let workspace = temporary.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let source = workspace.join("store.ts");
        std::fs::write(&source, "export const tileFixture = 42;").expect("source");
        let project = {
            let db = state.orchestrator.sink().db().lock().expect("db");
            create_project(&*db, &CreateProjectInput::new(workspace.to_string_lossy()))
                .expect("project")
        };
        let api=Router::new().route("/v1/chat/completions",post(|Json(body):Json<Value>|async move {
            let prompt=body["messages"][0]["content"].as_str().expect("input");
            assert_eq!(body["model"],"test-model");
            assert!(prompt.contains("store.ts"));
            let answer=if prompt.contains("export const tileFixture = 42;"){
                json!({"summary":"Add a feature","operations":[{"op":"create","target":{"kind":"feature","id":"counter"},"fields":{"title":"Counter","brief":"Present the count"},"reason":"Show the value"}]})
            }else{
                json!({"lookup":{"paths":["store.ts"]}})
            };
            Json(json!({"choices":[{"message":{"content":answer.to_string()}}]}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}/v1", listener.local_addr().expect("address"));
        let server = tokio::spawn(async move {
            axum::serve(listener, api).await.expect("serve");
        });
        std::fs::write(&state.paths.settings_path,json!({"textGenerators":{"local":{"enabled":true,"kind":"openaiCompatible","baseUrl":url}}}).to_string()).expect("settings");
        let mut input = json!({"projectId":project.id,"requestId":"fixture","stage":"spec","tile":{"kind":"project","id":project.id},"label":"Project","drafts":{"features":{}},"modelSelection":{"instanceId":"local","model":"test-model"},"messages":["Create a feature for this value"]});
        let reply = assert_ok(
            route(&state, "workflowBoard.tilePropose", input.clone()).await,
            "proposal",
        );
        server.abort();
        assert_eq!(reply["operations"][0]["target"]["id"], "counter");
        input["proposal"] = reply;
        let base = assert_ok(
            route(&state, "workflowBoard.tileValidate", input.clone()).await,
            "apply",
        );
        assert_eq!(base["cards"], json!([]));
        std::fs::write(source, "export const tileFixture = 100;").expect("updated checkout");
        let stale_error = assert_err_tag(
            route(&state, "workflowBoard.tileValidate", input).await,
            "TileAssistantError",
            "stale",
        );
        assert_eq!(stale_error["code"], "stale_context");
    }

    #[tokio::test]
    async fn cancellation_is_project_scoped_and_cleanup_preserves_replacement_requests() {
        let (_temporary, state) = build_test_state();
        let key = ("project".to_owned(), "request".to_owned());
        let token = Uuid::new_v4();
        let (sender, receiver) = oneshot::channel();
        state
            .tile_assistant_requests
            .0
            .lock()
            .expect("requests")
            .insert(key.clone(), (token, sender));
        let guard = ActiveRequest {
            state: Arc::clone(&state),
            key: key.clone(),
            token,
        };
        let unrelated = assert_ok(
            dispatch(
                &state,
                "workflowBoard.tileCancel",
                json!({ "projectId": "another", "requestId": "request" }),
            )
            .await,
            "unrelated cancellation",
        );
        assert_eq!(unrelated["cancelled"], false);
        let cancelled = assert_ok(
            dispatch(
                &state,
                "workflowBoard.tileCancel",
                json!({ "projectId": "project", "requestId": "request" }),
            )
            .await,
            "cancellation",
        );
        assert_eq!(cancelled["cancelled"], true);
        receiver.await.expect("cancel signal");
        let replacement = Uuid::new_v4();
        let (sender, _receiver) = oneshot::channel();
        state
            .tile_assistant_requests
            .0
            .lock()
            .expect("requests")
            .insert(key.clone(), (replacement, sender));
        drop(guard);
        assert_eq!(
            state
                .tile_assistant_requests
                .0
                .lock()
                .expect("requests")
                .get(&key)
                .expect("replacement retained")
                .0,
            replacement
        );
        drop(ActiveRequest {
            state: Arc::clone(&state),
            key: key.clone(),
            token: replacement,
        });
        assert!(
            !state
                .tile_assistant_requests
                .0
                .lock()
                .expect("requests")
                .contains_key(&key)
        );
    }
}
