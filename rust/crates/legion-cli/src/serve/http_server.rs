//! HTTP router construction and owned server task lifecycle.

use super::{AppState, ServeError, a2a_adapter, surface_routes, voice_ws, ws_mcp};
use axum::extract::State;
use axum::routing::{any, get, post};
use axum::serve::ListenerExt as _;
use axum::{Json, Router};
use legion_contracts::environment::ExecutionEnvironmentDescriptor;
use legion_orchestrator::Orchestrator;
use legion_persistence::CancellationToken;
use legion_server_runtime::{
    ManagedSpecMcp, RuntimeHttpState, runtime_api_router, static_assets_router,
};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
pub(super) fn spawn_http_server(
    listener: TcpListener,
    router: axum::Router,
    shutdown_rx: oneshot::Receiver<()>,
    fence: CancellationToken,
) -> JoinHandle<Result<(), std::io::Error>> {
    let listener = listener.tap_io(|socket| {
        let _ = socket.set_nodelay(true);
    });
    tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                tokio::select! {_ = shutdown_rx=>{},()=fence.cancelled()=>{}}
            })
            .await
    })
}

pub(super) fn initialize_managed_spec_mcp(
    orchestrator: &Orchestrator,
    listener: SocketAddr,
) -> Result<Option<Arc<ManagedSpecMcp>>, ServeError> {
    let conn = orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| ServeError::ServerTask("database lock poisoned".to_owned()))?;
    ManagedSpecMcp::invalidate_previous_process(&conn)
        .map_err(|error| ServeError::ServerTask(error.to_string()))?;
    Ok(ManagedSpecMcp::for_listener(listener).map(Arc::new))
}

pub(super) fn build_server_router(
    state: Arc<AppState>,
    runtime_http: Arc<RuntimeHttpState>,
    static_dir: Option<std::path::PathBuf>,
) -> Router {
    Router::new()
        .route(
            "/.well-known/legioncode/environment",
            get(handle_environment),
        )
        .route(
            "/.well-known/agent.json",
            get(a2a_adapter::handle_agent_card),
        )
        .route("/a2a", post(a2a_adapter::handle_a2a_post))
        .route("/ws", get(ws_mcp::handle_ws))
        .route("/ws/voice", get(voice_ws::handle_voice_ws))
        .route("/mcp", any(ws_mcp::handle_mcp))
        .route("/__surface/app", get(surface_routes::handle_surface_app))
        .route("/__surface/app/", get(surface_routes::handle_surface_app))
        .route(
            "/__surface/app/{*path}",
            get(surface_routes::handle_surface_app),
        )
        .with_state(state)
        .merge(runtime_api_router(runtime_http))
        .fallback_service(static_assets_router(static_dir))
}

async fn handle_environment(
    State(state): State<Arc<AppState>>,
) -> Json<ExecutionEnvironmentDescriptor> {
    Json(state.descriptor.clone())
}
