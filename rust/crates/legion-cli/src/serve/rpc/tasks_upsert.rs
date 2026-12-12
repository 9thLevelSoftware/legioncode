//! Scheduled task save transport adapter.

use super::super::AppState;
use super::{task_err, task_service};
use legion_protocol::rpc_codec::RpcExit;
use serde_json::Value;

pub(super) fn upsert_task(state: &AppState, payload: Value) -> RpcExit {
    match task_service(state).upsert(payload) {
        Ok(value) => RpcExit::Success { value },
        Err(error) => task_err(&error),
    }
}
