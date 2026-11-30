use std::sync::OnceLock;

pub(crate) fn epoch() -> &'static str {
    static EPOCH: OnceLock<String> = OnceLock::new();
    EPOCH.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

pub(crate) fn record(
    orchestrator: &legion_orchestrator::Orchestrator,
    mode: &crate::outbox_turn_dispatch::ProviderDriverMode,
    run: &legion_contracts::orchestration::Run,
) -> Result<(), crate::ServerRuntimeError> {
    use crate::outbox_turn_dispatch::ProviderDriverMode;
    if matches!(
        mode,
        ProviderDriverMode::AcpCli(_)
            | ProviderDriverMode::CodexAppServer(_)
            | ProviderDriverMode::ClaudeStreamJson(_)
            | ProviderDriverMode::CursorSidecar(_)
            | ProviderDriverMode::PiCli(_)
    ) {
        let conn = orchestrator.sink().db().lock().map_err(|_| {
            crate::ServerRuntimeError::Persistence("Provider owner database lock failed".into())
        })?;
        legion_persistence::execution_objective_repo::process_owner::record(
            &conn,
            epoch(),
            run.thread_id.as_str(),
            run.id.as_str(),
        )
        .map_err(|error| crate::ServerRuntimeError::Persistence(error.to_string()))?;
    }
    Ok(())
}
